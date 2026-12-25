use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use grafting::servo::{
    PageRequest, RequestDecision, RequestFilter, RequestKind, ServoEvent, ServoFactory,
    ServoProducerConfig, ServoSurface, ServoViewRequest, pump, shutdown,
};
use grafting::{FrameTransfer, wgpu};

const PATIENCE: Duration = Duration::from_secs(20);

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Page</title>
<script>
const seen = [];
const note = what => { seen.push(what); document.title = seen.sort().join(',') };
const answers = (name, address) =>
  fetch(address).then(answer => note(name + ' ' + answer.status), () => note(name + ' failed'));
addEventListener('message', event => note(event.data));
setInterval(() => fetch('/alive?' + location.pathname), 100);
</script>
<link rel=stylesheet href="/ads/style.css" onload="note('style')">
<script src="/ads/script.js"></script>
<img src="/ads/picture.png" onload="note('picture')">
<img src="/kept.png" onload="note('kept')">
<img src="/hop.png" onload="note('hop')">
<iframe src="http://localhost:PORT/frame"></iframe>
<iframe src="http://localhost:PORT/ads/frame"></iframe>
<script>
answers('data', '/ads/data');
answers('shared data', 'http://localhost:PORT/data?from=elsewhere');
new Worker('/worker.js').onmessage = event => note('worker ' + event.data);
new SharedWorker('/shared.js?' + Math.random()).port.onmessage = event => note('shared worker ' + event.data);
navigator.sendBeacon('/ads/beacon', 'x');
const socket = new WebSocket('ws://127.0.0.1:PORT/ads/socket');
socket.onerror = () => note('socket failed');
</script>"#;

const FRAME: &str = r#"<!doctype html><script>parent.postMessage('frame', '*')</script>
<img src="/ads/in-frame.png" onload="parent.postMessage('frame picture', '*')">"#;

const WORKER: &str = "fetch('/ads/from-worker')\
    .then(answer => postMessage(answer.status), () => postMessage('failed'))";

const SHARED: &str = "onconnect = event => fetch('/ads/from-shared-worker')\
    .then(answer => answer.status, () => 'failed')\
    .then(answer => event.ports[0].postMessage(answer)).then(() => setTimeout(close, 1000))";

const PICTURE: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 1, 0, 1, 0, 0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0x21,
    0xf9, 4, 1, 0, 0, 0, 0, 0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, 0x3b,
];

struct Site {
    port: u16,
    served: Arc<Mutex<BTreeSet<String>>>,
}

impl Site {
    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = Arc::new(Mutex::new(BTreeSet::new()));
        let log = served.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = log.clone();
                std::thread::spawn(move || answer(stream, port, &log));
            }
        });
        Self { port, served }
    }

    fn page(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn served(&self, path: &str) -> bool {
        self.served.lock().unwrap().contains(path)
    }

    fn serves(&self, wanted: &[&str], browser: &mut Browser) {
        let ads = || {
            let served = self.served.lock().unwrap();
            let ads = served.iter().filter(|path| path.starts_with("/ads/"));
            ads.cloned().collect::<Vec<_>>()
        };
        browser.until("everything is served", |_| ads().len() >= wanted.len());
        assert_eq!(ads(), wanted);
        self.served.lock().unwrap().clear();
    }
}

fn answer(mut stream: TcpStream, port: u16, log: &Mutex<BTreeSet<String>>) -> Option<()> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let path = head.split(' ').nth(1)?.to_owned();
    log.lock().unwrap().insert(path.clone());
    let place = |text: &str| text.replace("PORT", &port.to_string()).into_bytes();
    let script = "text/javascript";
    let (status, kind, body) = match path.split('?').next()? {
        "/hop.png" => (
            "302 Found\r\nLocation: /ads/hopped.png",
            "text/plain",
            vec![],
        ),
        "/moved" => ("302 Found\r\nLocation: /page?moved", "text/plain", vec![]),
        "/page" | "/ads/page" => ("200 OK", "text/html", place(PAGE)),
        "/frame" => ("200 OK", "text/html", place(FRAME)),
        "/ads/frame" => {
            let body = "<script>parent.postMessage('ad frame', '*')</script>";
            ("200 OK", "text/html", place(body))
        },
        "/worker.js" => ("200 OK", script, place(WORKER)),
        "/shared.js" => ("200 OK", script, place(SHARED)),
        "/ads/script.js" => ("200 OK", script, place("note('script')")),
        "/ads/style.css" => ("200 OK", "text/css", vec![]),
        path if path.ends_with(".png") => ("200 OK", "image/gif", PICTURE.to_vec()),
        _ => ("200 OK", "text/plain", b"plain".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\nCache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(&body).ok()
}

struct Browser {
    view: ServoSurface,
    events: Vec<ServoEvent>,
}

impl Browser {
    fn open(factory: &ServoFactory, url: String) -> Self {
        let (width, height) = (320, 180);
        let request = ServoViewRequest { url, width, height };
        let view = factory.build(&request).unwrap();
        let events = Vec::new();
        Self { view, events }
    }

    fn turn(&mut self) {
        pump().unwrap();
        self.view.acquire_host_frame().unwrap();
        while let Some(event) = self.view.poll_event() {
            self.events.push(event);
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "not yet: {what}; {:?}",
                self.events
            );
            self.turn();
        }
    }

    fn settles_on(&mut self, notes: &str) {
        self.until(notes, |browser| {
            let mut events = browser.events.iter().rev();
            events.any(|event| matches!(event, ServoEvent::NavigationFinished { .. }))
                && browser.title() == Some(notes)
        });
    }

    fn title(&self) -> Option<&str> {
        self.events.iter().rev().find_map(|event| match event {
            ServoEvent::TitleChanged { title } => Some(title.as_str()),
            _ => None,
        })
    }

    fn addresses(&mut self) -> BTreeSet<String> {
        let events = std::mem::take(&mut self.events);
        let addresses = events.into_iter().filter_map(|event| match event {
            ServoEvent::AddressChanged { url } => Some(url),
            _ => None,
        });
        addresses.collect()
    }
}

const STOPPED: &str = "data failed,frame,hop,kept,shared data 200,shared worker failed,\
                       socket failed,worker failed";

const EVERYTHING: &str = "ad frame,data 200,frame,frame picture,hop,kept,picture,script,\
                          shared data 200,shared worker 200,socket failed,style,worker 200";

fn main() {
    if !std::env::args().any(|argument| argument == "--ignored") {
        println!("test every_request_is_put_to_the_host ... ignored, starts Servo");
        return;
    }
    let folder = std::env::temp_dir().join(format!("grafting-filter-{}", std::process::id()));
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let device = pollster::block_on(adapter.request_device(&Default::default()));
    let (device, queue) = device.unwrap();
    let factory = ServoFactory::new_with_transfer(
        ServoProducerConfig::new("filter", &folder),
        device,
        queue,
        Arc::new(|| {}),
        FrameTransfer::CpuOnly,
    )
    .unwrap();
    let site = Site::open();
    let asked: Arc<Mutex<Vec<PageRequest>>> = Default::default();
    let log = asked.clone();
    let filter = RequestFilter::new(move |request| {
        log.lock().unwrap().push(request.clone());
        match request.url.split_once("?from=") {
            Some((clean, _)) => RequestDecision::Redirect(clean.to_owned()),
            None if request.url.contains("/ads/") => RequestDecision::Block,
            None => RequestDecision::Allow,
        }
    });
    let take = || std::mem::take(&mut *asked.lock().unwrap());
    factory.set_request_filter(Some(filter.clone())).unwrap();

    let mut browser = Browser::open(&factory, site.page("/page?from=elsewhere"));
    browser.settles_on(STOPPED);
    assert_eq!(browser.addresses(), [site.page("/page")].into());
    assert!(!site.served("/page?from=elsewhere"));
    site.serves(&["/ads/hopped.png"], &mut browser);
    let first = take();
    for (address, kind, page) in [
        ("/page?from=elsewhere", RequestKind::Page, None),
        ("/page", RequestKind::Page, None),
        ("/ads/style.css", RequestKind::Style, Some("/page")),
        ("/ads/script.js", RequestKind::Script, Some("/page")),
        ("/ads/picture.png", RequestKind::Image, Some("/page")),
        ("/ads/data", RequestKind::Data, Some("/page")),
        ("/data?from=elsewhere", RequestKind::Data, Some("/page")),
        ("/ads/beacon", RequestKind::Ping, None),
        ("/ads/socket", RequestKind::Socket, Some("/page")),
        ("/worker.js", RequestKind::Other, Some("/page")),
        ("/ads/from-worker", RequestKind::Data, Some("/page")),
        ("/ads/from-shared-worker", RequestKind::Data, Some("/page")),
        ("/frame", RequestKind::Frame, Some("/page")),
        ("/ads/frame", RequestKind::Frame, Some("/page")),
        ("/ads/in-frame.png", RequestKind::Image, Some("/page")),
    ] {
        let request = first.iter().find(|request| request.url.ends_with(address));
        let request = request.unwrap_or_else(|| panic!("{address} was not put to the host"));
        let page = page.map(|page| site.page(page));
        assert_eq!((request.kind, &request.page), (kind, &page), "{address}");
    }
    let by = |end: &str| {
        let request = first.iter().find(|request| request.url.ends_with(end));
        request.unwrap().clone()
    };
    let elsewhere = format!("http://localhost:{}/frame", site.port);
    assert_eq!(by("in-frame.png").asker, Some(elsewhere));
    assert_eq!(by("/ads/beacon").asker, Some(site.page("/page")));
    assert!(by("/ads/socket").url.starts_with("ws://"));
    assert!(first.iter().all(|request| !request.url.contains("hopped")));

    browser.view.load_url(&site.page("/ads/page")).unwrap();
    browser.until("the blocked page is asked for", |_| {
        let asked = asked.lock().unwrap();
        asked
            .iter()
            .any(|request| request.url.ends_with("/ads/page"))
    });
    site.served.lock().unwrap().clear();
    browser.until("the old page lives on", |_| site.served("/alive?/page"));
    assert_eq!(browser.addresses(), [].into());

    browser.view.load_url(&site.page("/moved")).unwrap();
    browser.settles_on(STOPPED);
    assert_eq!(browser.addresses(), [site.page("/page?moved")].into());
    let mut hops = take();
    hops.retain(|request| request.kind == RequestKind::Page);
    let hops: Vec<_> = hops.into_iter().map(|request| request.url).collect();
    assert_eq!(hops, [site.page("/ads/page"), site.page("/moved")]);

    drop(browser);
    let mut browser = Browser::open(&factory, site.page("/ads/page"));
    browser.until("the empty page is there", |browser| {
        let mut events = browser.events.iter();
        events.any(|event| matches!(event, ServoEvent::NavigationFinished { .. }))
    });
    browser.events.clear();
    browser.view.load_url(&site.page("/page")).unwrap();
    browser.settles_on(STOPPED);
    site.serves(&["/ads/hopped.png"], &mut browser);

    factory.set_request_filter(None).unwrap();
    take();
    browser.events.clear();
    browser.view.load_url(&site.page("/ads/page")).unwrap();
    browser.settles_on(EVERYTHING);
    let everything = [
        "/ads/beacon",
        "/ads/data",
        "/ads/frame",
        "/ads/from-shared-worker",
        "/ads/from-worker",
        "/ads/hopped.png",
        "/ads/in-frame.png",
        "/ads/page",
        "/ads/picture.png",
        "/ads/script.js",
        "/ads/socket",
        "/ads/style.css",
    ];
    site.serves(&everything, &mut browser);
    assert_eq!(take(), []);

    browser.view.set_request_filter(Some(filter));
    let viewless: Arc<Mutex<Vec<PageRequest>>> = Default::default();
    let log = viewless.clone();
    let filter = RequestFilter::new(move |request| {
        log.lock().unwrap().push(request.clone());
        RequestDecision::Allow
    });
    factory.set_request_filter(Some(filter)).unwrap();
    browser.events.clear();
    browser.view.load_url(&site.page("/page")).unwrap();
    browser.settles_on(STOPPED);
    site.serves(&["/ads/beacon", "/ads/hopped.png"], &mut browser);
    let viewless = viewless.lock().unwrap();
    assert!(
        viewless
            .iter()
            .all(|request| request.url == site.page("/ads/beacon"))
    );

    drop(browser);
    shutdown().unwrap();
    let _ = std::fs::remove_dir_all(folder);
    println!("test every_request_is_put_to_the_host ... ok");
}
