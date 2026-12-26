//! Paid streaming services whose own websites open inside the app.
//!
//! The site handles sign-in, subscription checks and playback itself. The app only gives it a
//! place on screen, so none of its content appears in the channel lists, guide or search.

#[derive(Debug, PartialEq, Eq)]
pub struct StreamingSite {
    pub name: &'static str,
    pub about: &'static str,
    pub url: &'static str,
}

pub static SITES: &[StreamingSite] = &[
    StreamingSite {
        name: "SonyLIV",
        about: "Sony channels, live sport, shows and films",
        url: "https://www.sonyliv.com/",
    },
    StreamingSite {
        name: "ZEE5",
        about: "Zee channels, shows and films",
        url: "https://www.zee5.com/",
    },
    StreamingSite {
        name: "JioHotstar",
        about: "Star channels, live cricket, shows and films",
        url: "https://www.hotstar.com/in",
    },
];
