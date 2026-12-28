use sensation_engine::{Detection, FrameError, LatestFrame, Profile, Router, Session, Tracker};

fn person(x: f32) -> Detection {
    Detection {
        class_id: 1,
        confidence: 0.91,
        xyxy: [x, 0.1, x + 0.2, 0.55],
    }
}

#[test]
fn rejects_stale_future_duplicate_and_malformed() {
    let mut t = Tracker::default();
    let x = person(0.1);
    let id = t.update(1010, 1000, &[x]).unwrap()[0].id;
    assert_eq!(
        t.update(1020, 1000, &[]).unwrap_err(),
        FrameError::OutOfOrder
    );
    assert_eq!(t.update(1021, 1022, &[]).unwrap_err(), FrameError::Future);
    assert_eq!(
        t.update(1030, 1020, &[person(f32::NAN)]).unwrap_err(),
        FrameError::Invalid
    );
    assert_eq!(
        t.update(1030, 1020, &[x; 65]).unwrap_err(),
        FrameError::Invalid
    );
    assert_eq!(t.update(1040, 1030, &[x]).unwrap()[0].id, id);
    assert_eq!(t.update(1200, 1040, &[]).unwrap_err(), FrameError::Stale);
}

#[test]
fn keeps_ids_through_reordering_and_short_gaps() {
    let mut t = Tracker::default();
    let (a, b) = {
        let tracks = t.update(0, 0, &[person(0.1), person(0.6)]).unwrap();
        (tracks[0].id, tracks[1].id)
    };
    let tracks = t.update(100, 100, &[person(0.61), person(0.12)]).unwrap();
    assert_eq!((tracks[0].id, tracks[1].id), (b, a));
    assert!((tracks[1].velocity[0] - 0.2).abs() < 0.001);
    assert!(t.update(150, 150, &[]).unwrap().is_empty());
    assert_eq!(t.update(200, 200, &[person(0.14)]).unwrap()[0].id, a);
    assert_ne!(t.update(500, 500, &[person(0.14)]).unwrap()[0].id, a);
}

#[test]
fn cannot_assign_one_track_twice_or_change_class() {
    let mut t = Tracker::default();
    let x = person(0.2);
    let id = t.update(10, 10, &[x]).unwrap()[0].id;
    let items = t
        .update(
            20,
            20,
            &[
                x,
                x,
                Detection { class_id: 2, ..x },
                Detection {
                    confidence: 0.2,
                    ..x
                },
            ],
        )
        .unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items.iter().filter(|v| v.id == id).count(), 1);
    assert_ne!(items[2].id, id);
    t.reset();
    assert_ne!(t.update(20, 20, &[x]).unwrap()[0].id, id);
}

#[test]
fn quality_changes_with_sustained_load() {
    let mut s = Session::new(None, Some(4096), 30).unwrap();
    assert_eq!(s.width(), 512);
    for i in 1..=60 {
        s.update(i * 40 + 10, i * 40, &[]).unwrap();
    }
    assert_eq!(s.width(), 640);
    for i in 61..=100 {
        s.update(i * 40 + 50, i * 40, &[]).unwrap();
    }
    assert_eq!(s.width(), 320);
    for i in 101..=120 {
        assert!(s.update(i * 40 + 200, i * 40, &[]).is_err());
    }
    assert_eq!(s.width(), 320);
    let mut small = Profile::new(30, 128).unwrap();
    for _ in 0..60 {
        small.observe(4)
    }
    assert_eq!(small.width(), 320);
    assert!(Profile::new(0, 128).is_err());
}

#[test]
fn mailbox_only_releases_the_latest_unexpired_frame() {
    let mut q = LatestFrame::default();
    q.submit(200, 190, 1).unwrap();
    q.submit(201, 200, 2).unwrap();
    assert!(q.submit(202, 180, 3).is_err());
    assert_eq!(q.take(204), Some((200, 2)));
    assert_eq!(q.take(205), None);
    q.submit(300, 299, 4).unwrap();
    assert_eq!(q.take(500), None);
}

#[test]
fn starter_models_route_both_languages_without_actions() {
    for size in ["compact", "standard"] {
        let mut r = Router::bundled(size).unwrap();
        for (text, label, status) in [
            ("Turn off the light", "none", "abstain"),
            ("Fahr den PC nicht runter", "none", "abstain"),
            ("Fahren Sie den Computer herunter", "shutdown", "confirm"),
            ("Restart my laptop", "restart", "confirm"),
            ("Wie spät ist es?", "time", "propose"),
            ("What is in front of me?", "look", "propose"),
            ("Can I cross now?", "none", "abstain"),
            ("Type Restart my laptop", "type", "confirm"),
        ] {
            let d = r.route(text);
            assert_eq!((d.tool.as_str(), d.status), (label, status), "{text}")
        }
    }
}
