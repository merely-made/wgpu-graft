use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

use servo::{ServoDelegate, WebResourceLoad, WebResourceRequest, WebResourceResponse, WebView};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum RequestKind {
    Page,
    Frame,
    Script,
    Style,
    Image,
    Font,
    Media,
    Data,
    Socket,
    Ping,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageRequest {
    pub url: String,
    pub method: String,
    pub kind: RequestKind,
    pub page: Option<String>,
    pub asker: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum RequestDecision {
    #[default]
    Allow,
    Block,
    Redirect(String),
}

type FilterFn = dyn Fn(&PageRequest) -> RequestDecision + Send + Sync;

#[derive(Clone)]
pub struct RequestFilter(Arc<FilterFn>);

impl RequestFilter {
    pub fn new(filter: impl Fn(&PageRequest) -> RequestDecision + Send + Sync + 'static) -> Self {
        Self(Arc::new(filter))
    }
}

impl std::fmt::Debug for RequestFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RequestFilter(..)")
    }
}

#[derive(Default)]
pub(super) struct Opening {
    address: RefCell<Option<Url>>,
    sent_on: Cell<bool>,
}

impl Opening {
    pub(super) fn ended(&self) {
        self.address.take();
    }

    pub(super) fn is_sent_on(&self) -> bool {
        self.sent_on.get()
    }

    fn page(&self, shown: Option<Url>, asker: Option<&str>) -> Option<Url> {
        let Some(opening) = self.address.borrow().clone() else {
            return shown;
        };
        let asker = asker.and_then(|asker| Url::parse(asker).ok());
        let asks = |page: &Url| {
            let asker = asker.as_ref();
            asker.is_none_or(|asker| asker.origin() == page.origin())
        };
        let page = Some(opening).filter(&asks);
        page.or_else(|| shown.filter(&asks)).or(asker)
    }
}

#[derive(Clone, Default)]
pub(super) struct SharedFilter(Rc<RefCell<Option<RequestFilter>>>);

impl SharedFilter {
    pub(super) fn set(&self, filter: Option<RequestFilter>) {
        self.0.replace(filter);
    }

    pub(super) fn is_set(&self) -> bool {
        self.0.borrow().is_some()
    }

    pub(super) fn judge(&self, load: WebResourceLoad, view: Option<(&WebView, &Opening)>) {
        let Some(filter) = self.0.borrow().clone() else {
            return;
        };
        let Some(mut request) = asked(load.request(), view.is_some()) else {
            return;
        };
        let shown = view.and_then(|(view, _)| view.url());
        let Some((_, opening)) = view.filter(|_| request.kind == RequestKind::Page) else {
            if let Some((_, opening)) = view {
                let page = opening.page(shown, request.asker.as_deref());
                request.page = page.map(String::from);
            }
            if (filter.0)(&request) == RequestDecision::Block {
                refuse(load, request.kind);
            }
            return;
        };
        let decision = (filter.0)(&request);
        let next = match &decision {
            RequestDecision::Redirect(address) if request.method == "GET" => {
                Url::parse(address).ok()
            },
            _ => None,
        };
        opening.sent_on.set(next.is_some());
        if next.is_some() {
            answer(load, 200, next);
        } else if decision != RequestDecision::Block {
            opening.address.replace(Url::parse(&request.url).ok());
        } else {
            answer(load, if shown.is_some() { 204 } else { 403 }, None);
        }
    }
}

impl ServoDelegate for SharedFilter {
    fn load_web_resource(&self, load: WebResourceLoad) {
        self.judge(load, None);
    }
}

fn asked(request: &WebResourceRequest, by_a_view: bool) -> Option<PageRequest> {
    if request.is_redirect || !matches!(request.url.scheme(), "http" | "https") {
        return None;
    }
    let socket = request.headers.contains_key("sec-websocket-key");
    let kind = match request.destination.as_str() {
        _ if socket => RequestKind::Socket,
        "document" => RequestKind::Page,
        "frame" | "iframe" => RequestKind::Frame,
        "script" => RequestKind::Script,
        "style" => RequestKind::Style,
        "image" => RequestKind::Image,
        "font" => RequestKind::Font,
        "audio" | "track" | "video" => RequestKind::Media,
        "" if by_a_view => RequestKind::Data,
        "" | "report" => RequestKind::Ping,
        _ => RequestKind::Other,
    };
    let mut url = request.url.as_str().to_owned();
    if socket {
        url.replace_range(..4, "ws");
    }
    let origin = request.headers.get("origin");
    let origin = origin.and_then(|origin| origin.to_str().ok());
    let origin = origin.filter(|origin| !socket && *origin != "null");
    let referrer = request
        .referrer_url
        .as_ref()
        .map(|referrer| referrer.as_str());
    Some(PageRequest {
        url,
        method: request.method.to_string(),
        kind,
        page: None,
        asker: origin.or(referrer).map(str::to_owned),
    })
}

fn refuse(load: WebResourceLoad, kind: RequestKind) {
    if kind == RequestKind::Frame {
        return answer(load, 403, None);
    }
    let answer = WebResourceResponse::new(load.request().url.as_url().clone());
    load.intercept(answer).cancel();
}

fn answer(load: WebResourceLoad, status: u16, next: Option<Url>) {
    let mut answer = WebResourceResponse::new(load.request().url.as_url().clone());
    answer.status_code = status.try_into().expect("a status code");
    let mut header = |name: &'static str, value: &str| {
        let value = value.try_into().expect("a header value");
        answer.headers.insert(name, value);
    };
    header("content-type", "text/html");
    if let Some(next) = next {
        header("refresh", &format!("0;url={next}"));
        header("referrer-policy", "no-referrer");
    }
    load.intercept(answer).finish();
}
