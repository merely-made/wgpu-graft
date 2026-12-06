// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The Servo adapter now lives in [`grafting::servo`] (grafting 0.6.4, features
//! `servo-adapter` and `servo`). This crate re-exports it so git consumers that
//! still name `grafting-servo` keep building; new code should depend on grafting.

pub use grafting;
pub use grafting::servo::*;
