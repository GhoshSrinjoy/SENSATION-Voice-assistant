use sensation_engine::{Detection, Session};

fn main() -> std::io::Result<()> {
    let mut session = Session::new(None, None, 30)?;
    println!("{:?}", session.router.route("Wie spät ist es?"));
    let input = [Detection {
        class_id: 1,
        confidence: 0.95,
        xyxy: [0.1, 0.1, 0.3, 0.7],
    }];
    println!("{:?}", session.update(1010, 1000, &input));
    println!("Suggested next width {}", session.width());
    Ok(())
}
