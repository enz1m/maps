//! Transit and place labels follow their next visible change only.
//! No callback here initiates a service request.
use crate::app::Msg;
use iced::{Subscription, futures::stream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Settling and outbound request spacing use elapsed time.
pub fn work(at: Instant) -> Subscription<Msg> {
    Subscription::run_with(at, |&at| {
        stream::once(async move {
            tokio::time::sleep_until(at.into()).await;
            Msg::Tick
        })
    })
}

#[cfg(target_os = "linux")]
async fn realtime(at: i64) -> Option<()> {
    use rustix::time::{
        Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
        timerfd_settime,
    };
    let fd = timerfd_create(
        TimerfdClockId::Realtime,
        TimerfdFlags::NONBLOCK | TimerfdFlags::CLOEXEC,
    )
    .ok()?;
    let spec = Itimerspec {
        it_interval: Timespec::default(),
        it_value: Timespec {
            tv_sec: at,
            tv_nsec: 0,
        },
    };
    timerfd_settime(
        &fd,
        TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET,
        &spec,
    )
    .ok()?;
    let io = async_io::Async::new_nonblocking(fd).ok()?;
    io.readable().await.ok()?;
    Some(())
}

/// Recheck after clock correction; do not wake a suspended machine.
pub fn labels(at: i64) -> Subscription<Msg> {
    Subscription::run_with(at, |&at| {
        stream::unfold(Some(at), |at| async move {
            let target = at?;
            if crate::data::now() < target {
                wait(target).await;
            }
            Some((Msg::Age, (crate::data::now() < target).then_some(target)))
        })
    })
}
async fn wait(at: i64) {
    #[cfg(target_os = "linux")]
    if realtime(at).await.is_some() {
        return;
    }
    let Some(until) = UNIX_EPOCH.checked_add(Duration::from_secs(at.max(0) as u64)) else {
        return;
    };
    while let Ok(d) = until.duration_since(SystemTime::now()) {
        if d.is_zero() {
            break;
        }
        tokio::time::sleep(d.min(Duration::from_secs(30))).await;
    }
}
