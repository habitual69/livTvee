use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::Semaphore;

enum LogoEntry {
    Loading,
    Ready(TextureHandle, Option<[Color32; 2]>),
    Failed,
}

struct LogoResult {
    url: String,
    image: Option<ColorImage>,
}

pub struct LogoCache {
    http: Client,
    rt: Arc<Runtime>,
    sem: Arc<Semaphore>,
    entries: HashMap<String, LogoEntry>,
    tx: UnboundedSender<LogoResult>,
    rx: UnboundedReceiver<LogoResult>,
}

impl LogoCache {
    pub fn new(rt: Arc<Runtime>) -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(6))
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .pool_max_idle_per_host(6)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .build()
            .unwrap_or_else(|_| Client::new());
        let (tx, rx) = unbounded_channel();
        Self {
            http,
            rt,
            sem: Arc::new(Semaphore::new(6)),
            entries: HashMap::new(),
            tx,
            rx,
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(res) = self.rx.try_recv() {
            match res.image {
                Some(img) => {
                    let palette = dominant_colors(&img);
                    let tex =
                        ctx.load_texture(format!("logo:{}", res.url), img, TextureOptions::LINEAR);
                    self.entries.insert(res.url, LogoEntry::Ready(tex, palette));
                }
                None => {
                    self.entries.insert(res.url, LogoEntry::Failed);
                }
            }
        }
    }

    pub fn get_or_fetch(&mut self, url: &str, ctx: &Context) -> Option<&TextureHandle> {
        if url.is_empty() {
            return None;
        }
        if !self.entries.contains_key(url) {
            if self.entries.len() > 4000 {
                self.entries.clear();
            }
            self.entries.insert(url.to_string(), LogoEntry::Loading);
            let http = self.http.clone();
            let sem = self.sem.clone();
            let tx = self.tx.clone();
            let url_owned = url.to_string();
            let ctx_clone = ctx.clone();

            self.rt.spawn(async move {
                let Ok(_permit) = sem.acquire().await else {
                    return;
                };
                let image = fetch_and_decode(&http, &url_owned).await;
                let _ = tx.send(LogoResult {
                    url: url_owned,
                    image,
                });
                ctx_clone.request_repaint();
            });
        }

        match self.entries.get(url) {
            Some(LogoEntry::Ready(tex, _)) => Some(tex),
            _ => None,
        }
    }

    /// Two backdrop colours taken from a loaded logo (None while loading or for grey logos).
    pub fn palette(&self, url: &str) -> Option<[Color32; 2]> {
        match self.entries.get(url) {
            Some(LogoEntry::Ready(_, p)) => *p,
            _ => None,
        }
    }
}

/// The two most prominent saturated hues in an image, darkened to sit behind white text.
/// Transparent, near-white, near-black and grey pixels are ignored.
fn dominant_colors(img: &ColorImage) -> Option<[Color32; 2]> {
    const BUCKETS: usize = 12;
    // (weight, r, g, b) sums per hue bucket.
    let mut acc = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); BUCKETS];
    let step = (img.pixels.len() / 4000).max(1);
    for px in img.pixels.iter().step_by(step) {
        let [r, g, b, a] = px.to_srgba_unmultiplied();
        if a < 128 {
            continue;
        }
        let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        if sat < 0.28 || max < 0.18 {
            continue;
        }
        let d = max - min;
        let hue = if d == 0.0 {
            0.0
        } else if max == rf {
            ((gf - bf) / d).rem_euclid(6.0)
        } else if max == gf {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        } / 6.0;
        let bucket = ((hue * BUCKETS as f32) as usize).min(BUCKETS - 1);
        let w = sat * max;
        let e = &mut acc[bucket];
        e.0 += w;
        e.1 += rf * w;
        e.2 += gf * w;
        e.3 += bf * w;
    }
    let mut order: Vec<usize> = (0..BUCKETS).filter(|i| acc[*i].0 > 0.0).collect();
    order.sort_by(|a, b| acc[*b].0.total_cmp(&acc[*a].0));
    let first = *order.first()?;
    let to_color = |i: usize| {
        let (w, r, g, b) = acc[i];
        // Normalise to a rich but dark tone so the wash never fights with text.
        let (r, g, b) = (r / w, g / w, b / w);
        let m = r.max(g).max(b).max(0.001);
        let k = 0.62 / m;
        Color32::from_rgb(
            (r * k * 255.0) as u8,
            (g * k * 255.0) as u8,
            (b * k * 255.0) as u8,
        )
    };
    // Second colour: next bucket at least two hues away, else a cooler shade of the first.
    let second = order
        .iter()
        .skip(1)
        .find(|i| {
            let d = (**i as isize - first as isize).rem_euclid(BUCKETS as isize);
            d >= 2 && d <= BUCKETS as isize - 2
        })
        .map(|i| to_color(*i))
        .unwrap_or_else(|| {
            let c = to_color(first);
            Color32::from_rgb(
                c.r() / 2,
                c.g() / 2,
                (c.b() as u16 * 3 / 4 + 40).min(255) as u8,
            )
        });
    Some([to_color(first), second])
}

async fn fetch_and_decode(http: &Client, url: &str) -> Option<ColorImage> {
    let resp = http.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    let dyn_img = image::load_from_memory(&bytes).ok()?;
    let rgba = dyn_img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_colors_finds_main_hue_and_ignores_white() {
        // 3/4 red, 1/4 white.
        let mut px = vec![Color32::from_rgb(220, 30, 30); 300];
        px.extend(vec![Color32::WHITE; 100]);
        let img = ColorImage {
            size: [20, 20],
            pixels: px,
        };
        let [a, _] = dominant_colors(&img).unwrap();
        assert!(a.r() > a.g() * 3 && a.r() > a.b() * 3, "{a:?}");
        let grey = ColorImage {
            size: [2, 2],
            pixels: vec![Color32::from_gray(128); 4],
        };
        assert!(dominant_colors(&grey).is_none());
    }
}
