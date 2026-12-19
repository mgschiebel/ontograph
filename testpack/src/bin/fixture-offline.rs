// Copyright (C) 2026 Michael Schiebel
// SPDX-License-Identifier: AGPL-3.0-only
//! Runs the fixture load with the network removed. The parent test executes it
//! inside `unshare -r -n`; reaching the network here invalidates the check.

use fixture_pack_check::{graph_path, load_graph_into, load_pack, pack_dir};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

fn main() {
    let unreachable = TcpStream::connect_timeout(
        &SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443),
        Duration::from_secs(2),
    );
    assert!(
        unreachable.is_err(),
        "the network is reachable; this run cannot prove an offline load"
    );

    let pack = load_pack(&pack_dir()).unwrap_or_else(|e| panic!("test pack does not load: {e}"));
    load_graph_into(&pack.store, &graph_path()).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        pack.store.iter().count() > 0,
        "the offline load produced no quads"
    );

    println!("OFFLINE_LOAD_OK");
}
