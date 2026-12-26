//! Destination checks, HTTPS requests and the state of each client of `/svc/web`.

mod hop;
mod house;
mod html;
mod letters;
pub mod page;
pub mod questions;
pub mod search;
pub mod worker;

pub use hop::{Limits, get, page_url};
pub use house::House;
