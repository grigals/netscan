//! `--bench`: how fast the parts are that run often. `--bench scan` also times a real scan.

use crate::store::{Col, Config, Device};
use crate::{engine, export, net, store, ui};
use std::hint::black_box;
use std::time::{Duration, Instant};

const DEVICES: u32 = 5000;
const ROUNDS: u32 = 20;

pub fn run(with_scan: bool) {
    crate::win::use_console();
    println!(
        "NetScan {}, {DEVICES} made-up devices, best of {ROUNDS}",
        env!("CARGO_PKG_VERSION")
    );
    let s = engine::start_demo();
    let list = many(&s.state().devices);
    {
        let mut st = s.state();
        st.devices = list.clone();
        st.range = (0, u32::MAX);
    }
    let cfg = Config::default();
    let by_name = Config {
        sort: Col::Name,
        ..Config::default()
    };
    show(
        "list, by address",
        best(|| ui::visible(&s.state(), &cfg).len()),
    );
    show(
        "list, by name",
        best(|| ui::visible(&s.state(), &by_name).len()),
    );
    show(
        "text of every cell",
        best(|| {
            list.iter()
                .flat_map(|d| Col::ALL.iter().map(|c| d.cell(*c).len()))
                .sum::<usize>()
        }),
    );
    show(
        "maker of every device",
        best(|| {
            list.iter()
                .map(|d| net::vendor(&d.mac).len())
                .sum::<usize>()
        }),
    );
    show(
        "CSV report",
        best(|| export::render("csv", &list, &Col::ALL).len()),
    );
    if with_scan {
        let s = engine::start(store::load_config(), false, false);
        let start = Instant::now();
        engine::scan(&s);
        let st = s.state();
        println!(
            "{:<24}{:>10.1?}  ({} addresses)",
            "real scan",
            start.elapsed(),
            st.total
        );
    }
}

fn many(few: &[Device]) -> Vec<Device> {
    let copy = |n: u32| {
        let mut d = few[n as usize % few.len()].clone();
        d.ip = d.ip.wrapping_add(n << 8);
        d.name = format!("{}-{}", d.name, n.wrapping_mul(7919) % DEVICES);
        d
    };
    (0..DEVICES).map(copy).collect()
}

fn best<T>(mut work: impl FnMut() -> T) -> Duration {
    let time = |_| {
        let start = Instant::now();
        black_box(work());
        start.elapsed()
    };
    (0..ROUNDS).map(time).min().unwrap_or_default()
}

fn show(what: &str, time: Duration) {
    println!("{what:<24}{time:>10.1?}");
}
