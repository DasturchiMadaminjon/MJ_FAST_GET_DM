//! Token bucket tezlik cheklovchi.
//!
//! Bir nechta yuklash bitta umumiy cheklovchini bo'lishishi mumkin
//! (global limit). `rate == 0` — cheklovsiz.

use std::sync::Mutex;
use std::time::Duration;

use tokio::time::Instant;

#[derive(Debug)]
struct Bucket {
    rate: u64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn refill(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        let cap = self.rate as f64; // 1 soniyalik "portlash"
        self.tokens = (self.tokens + elapsed * self.rate as f64).min(cap);
    }
}

/// Bayt/soniya bo'yicha cheklovchi.
#[derive(Debug)]
pub struct RateLimiter {
    bucket: Mutex<Bucket>,
}

impl RateLimiter {
    /// `bytes_per_sec == 0` — cheklovsiz.
    pub fn new(bytes_per_sec: u64) -> Self {
        Self {
            bucket: Mutex::new(Bucket {
                rate: bytes_per_sec,
                tokens: bytes_per_sec as f64,
                last: Instant::now(),
            }),
        }
    }

    /// Joriy limit.
    pub fn rate(&self) -> u64 {
        self.bucket.lock().map(|b| b.rate).unwrap_or(0)
    }

    /// Limitni o'zgartiradi (ish davomida ham).
    pub fn set_rate(&self, bytes_per_sec: u64) {
        if let Ok(mut b) = self.bucket.lock() {
            b.refill();
            b.rate = bytes_per_sec;
            b.tokens = b.tokens.min(bytes_per_sec as f64);
        }
    }

    /// `n` bayt uchun ruxsat kutadi.
    pub async fn acquire(&self, n: usize) {
        let wait = {
            let Ok(mut b) = self.bucket.lock() else {
                return;
            };
            if b.rate == 0 {
                return;
            }
            b.refill();
            b.tokens -= n as f64;
            if b.tokens >= 0.0 {
                None
            } else {
                Some(Duration::from_secs_f64(-b.tokens / b.rate as f64))
            }
        };
        if let Some(d) = wait {
            tokio::time::sleep(d).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn unlimited_does_not_wait() {
        let rl = RateLimiter::new(0);
        let t0 = Instant::now();
        for _ in 0..100 {
            rl.acquire(10_000_000).await;
        }
        assert_eq!(t0.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn limits_throughput_to_rate() {
        let rl = RateLimiter::new(100_000);
        let t0 = Instant::now();
        for _ in 0..10 {
            rl.acquire(50_000).await; // jami 500 KB, 100 KB/s, 100 KB burst
        }
        let secs = t0.elapsed().as_secs_f64();
        assert!((3.9..=4.1).contains(&secs), "kutilgan ~4s, olindi {secs}");
    }

    #[tokio::test(start_paused = true)]
    async fn set_rate_to_zero_removes_limit() {
        let rl = RateLimiter::new(1);
        rl.set_rate(0);
        let t0 = Instant::now();
        rl.acquire(1_000_000).await;
        assert_eq!(t0.elapsed(), Duration::ZERO);
        assert_eq!(rl.rate(), 0);
    }
}
