#![allow(clippy::unwrap_used)]
use super::*;

fn cfg() -> Config {
    Config {
        ring: 8,
        replay_max: 6,
        queue: 4,
        conns_per_user: 2,
        channels_per_conn: 3,
        ..Default::default()
    }
}
fn u() -> Uuid {
    Uuid::now_v7()
}
fn publish(h: &Hub<u32>, ch: Uuid, e: u32) -> String {
    let p = h.begin(ch, e);
    let id = p.id.clone();
    let out = p
        .targets
        .iter()
        .map(|t| (t.0, Delivery::Send(e.to_string().into())))
        .collect();
    h.finish(p, out);
    id
}
fn drain(h: &mut Handle<u32>) -> Vec<Out> {
    std::iter::from_fn(|| h.rx.try_recv().ok()).collect()
}

#[test]
fn tickets_are_single_use_expiring_and_capped() {
    let h: Hub<u32> = Hub::new(Config {
        ticket_ttl: Duration::from_millis(30),
        tickets_per_user: 2,
        ..cfg()
    });
    let me = u();
    let t = h.issue_ticket(me, vec![1]).unwrap();
    assert_eq!(h.redeem_ticket(&t), Some((me, vec![1])));
    assert_eq!(h.redeem_ticket(&t), None);
    let old = h.issue_ticket(me, vec![1]).unwrap();
    assert!(h.issue_ticket(me, vec![1]).is_some());
    assert!(h.issue_ticket(me, vec![1]).is_none(), "vượt trần vé");
    assert!(
        h.issue_ticket(u(), vec![2]).is_some(),
        "trần tính theo người"
    );
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(h.redeem_ticket(&old), None, "vé hết hạn");
    assert!(h.issue_ticket(me, vec![1]).is_some(), "vé hết hạn được dọn");
}

#[test]
fn resume_boundaries() {
    let h: Hub<u32> = Hub::new(cfg());
    let (a, b) = (u(), u());
    let connect = |last: &str| h.connect(u(), vec![], &[a], Some(last)).1;
    let start = h.connect(u(), vec![], &[a], None).2;
    assert_eq!(connect(&start), Resume::Replay(vec![]));
    let ids: Vec<String> = (0..4)
        .map(|i| publish(&h, if i % 2 == 0 { a } else { b }, i))
        .collect();
    // Chỉ kênh đã đăng ký, chỉ sau điểm đã biết.
    let want =
        |v: &[u32]| Resume::Replay(v.iter().map(|i| (ids[*i as usize].clone(), *i)).collect());
    assert_eq!(connect(&start), want(&[0, 2]));
    assert_eq!(connect(&ids[0]), want(&[2]));
    assert_eq!(connect(&ids[3]), want(&[]));
    // Vừa đủ ring (8): điểm ngay trước phần tử cũ nhất còn nối được, trước nữa thì không.
    for i in 4..9 {
        publish(&h, b, i);
    }
    assert_eq!(connect(&start), Resume::Resync);
    assert_eq!(connect(&ids[0]), want(&[2]));
    // Vượt replay_max.
    for i in 0..7 {
        publish(&h, a, i);
    }
    let last8 = h
        .connect(
            u(),
            vec![],
            &[a],
            Some(&format!("{}.9", h.state().epoch.clone())),
        )
        .1;
    assert_eq!(last8, Resume::Resync);
    for bad in [
        "",
        "x",
        "x.1",
        "9",
        &format!("{}.999", h.state().epoch.clone()),
    ] {
        assert_eq!(connect(bad), Resume::Resync, "{bad}");
    }
}

/// Nối giữa lúc một sự kiện đang phát: nhận đúng một lần (qua phát lại), không mất, không trùng.
#[test]
fn connecting_between_begin_and_finish_gets_event_exactly_once() {
    let h: Hub<u32> = Hub::new(cfg());
    let ch = u();
    let (mut x, _, start) = h.connect(u(), vec![], &[ch], None);
    let p = h.begin(ch, 7);
    let (mut y, r, head) = h.connect(u(), vec![], &[ch], Some(&start));
    assert_eq!(r, Resume::Replay(vec![(p.id.clone(), 7)]));
    assert_eq!(head, p.id);
    // Cả khi người gọi (sai) đưa y vào danh sách phát thì cũng không trùng.
    let out = vec![
        (x.id, Delivery::Send("7".into())),
        (y.id, Delivery::Send("7".into())),
    ];
    // Pong trước khi phát xong không được hứa id chưa phát.
    h.pong(x.id);
    h.pong(y.id); // nhưng cũng không lùi trước điểm y đã nối
    h.finish(p, out);
    assert_eq!(drain(&mut x), [Out::Pong(start), Out::Text("7".into())]);
    assert_eq!(drain(&mut y), [Out::Pong(head)]);
    publish(&h, ch, 8);
    assert_eq!(drain(&mut y), [Out::Text("8".into())]);
}

#[test]
fn slow_consumer_is_cut_and_others_unaffected() {
    let h: Hub<u32> = Hub::new(cfg());
    let ch = u();
    let (slow, _, _) = h.connect(u(), vec![], &[ch], None);
    let (mut ok, _, _) = h.connect(u(), vec![], &[ch], None);
    let mut got = 0;
    for i in 0..50 {
        publish(&h, ch, i);
        got += drain(&mut ok).len();
    }
    assert_eq!(got, 50);
    assert!(slow.killed.is_cancelled());
    assert_eq!(slow.reason(), Some(Kill::TooSlow));
    assert_eq!(h.connections(), 1);
}

#[test]
fn revoke_replace_session_reset_and_cleanup() {
    let h: Hub<u32> = Hub::new(cfg());
    let (ch, me) = (u(), u());
    let (mut a, _, start) = h.connect(me, vec![1], &[ch], None);
    let p = h.begin(ch, 1);
    h.finish(p, vec![(a.id, Delivery::Revoke)]);
    publish(&h, ch, 2);
    assert_eq!(
        drain(&mut a),
        [Out::Revoked(ch)],
        "sau thu hồi không nhận gì nữa"
    );
    // Trần kênh.
    assert!(!h.subscribe(a.id, &[u(), u(), u(), u()]));
    assert!(h.subscribe(a.id, &[ch, ch, u()]));
    // Epoch mới ⇒ báo resync, điểm cũ vô hiệu.
    h.reset();
    assert!(matches!(&drain(&mut a)[..], [Out::Resync(i)] if *i != start));
    assert_eq!(
        h.connect(u(), vec![9], &[ch], Some(&start)).1,
        Resume::Resync
    );
    // Kết nối thứ 3 của cùng người ⇒ cái cũ nhất nhường chỗ.
    let (b, _, _) = h.connect(me, vec![1], &[ch], None);
    let (c, _, _) = h.connect(me, vec![2], &[ch], None);
    assert_eq!(a.reason(), Some(Kill::Replaced));
    assert!(!b.killed.is_cancelled());
    h.close_sessions(&[vec![1]]);
    assert_eq!((b.reason(), c.reason()), (Some(Kill::SessionEnded), None));
    drop((a, b, c));
    let st = h.state();
    assert!(
        st.conns.is_empty() && st.by_channel.is_empty(),
        "không rò rỉ"
    );
}

/// Thuộc tính: chuỗi ngẫu nhiên gửi/rớt mạng/nối lại ⇒ client nối lại được thì có đủ, đúng thứ tự, không trùng.
#[test]
fn random_disconnects_never_lose_or_duplicate() {
    use rand::{Rng, SeedableRng};
    let (mut replays, mut resyncs) = (0, 0);
    for seed in 0..300u64 {
        let mut r = rand::rngs::StdRng::seed_from_u64(seed);
        let h: Hub<u32> = Hub::new(Config { queue: 64, ..cfg() });
        let (ch, other) = (u(), u());
        let (mut conn, _, at) = h.connect(u(), vec![], &[ch], None);
        let mut conn_opt = Some(conn);
        let (mut last, mut seen, mut truth, mut n) = (at, vec![], vec![], 0u32);
        // id của từng sự kiện để client cập nhật điểm nối.
        let mut id_of = HashMap::new();
        for _ in 0..120 {
            match r.random_range(0..10) {
                0..=5 => {
                    n += 1;
                    let mine = r.random_bool(0.7);
                    let id = publish(&h, if mine { ch } else { other }, n);
                    if mine {
                        truth.push(n);
                        id_of.insert(n, id);
                    }
                }
                6 => {
                    if let Some(c) = &conn_opt {
                        h.pong(c.id);
                    }
                }
                7 => conn_opt = None, // rớt: những gì còn trong hàng đợi bị mất
                8 => {
                    if let Some(c) = conn_opt.as_mut() {
                        for o in drain(c) {
                            match o {
                                Out::Text(t) => {
                                    let e: u32 = t.parse().unwrap();
                                    seen.push(e);
                                    last = id_of[&e].clone();
                                }
                                Out::Pong(i) => last = i,
                                o => panic!("{o:?}"),
                            }
                        }
                    }
                }
                _ if conn_opt.is_none() => {
                    let (c, res, at) = h.connect(u(), vec![], &[ch], Some(&last));
                    match res {
                        Resume::Replay(v) => {
                            replays += 1;
                            seen.extend(v.into_iter().map(|x| x.1));
                        }
                        Resume::Resync => {
                            resyncs += 1;
                            seen = truth.clone(); // tải lại qua REST
                        }
                        Resume::Fresh => unreachable!(),
                    }
                    last = at;
                    conn_opt = Some(c);
                }
                _ => {}
            }
            assert_eq!(seen, truth[..seen.len()], "seed {seed}");
        }
        if let Some(c) = conn_opt.take() {
            conn = c;
            for o in drain(&mut conn) {
                if let Out::Text(t) = o {
                    seen.push(t.parse().unwrap());
                }
            }
            assert_eq!(seen, truth, "seed {seed}");
        }
    }
    assert!(replays > 100 && resyncs > 20, "{replays} {resyncs}");
}
