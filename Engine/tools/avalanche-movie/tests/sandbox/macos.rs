use super::*;

fn compare_pictures() -> Result<usize, String> {
    let (settings, expect) = tiny(true);
    let mut child = Isolated::spawn_program(Path::new(PROGRAM), None, &settings, &expect)?;
    let mut reference = ssx_movie::av1::Decoder::new(&settings, expect)?;
    reference.planes_only();
    let mut count = 0;
    for (index, unit) in tiny_units().into_iter().enumerate() {
        let pts = index as i64 * 33_333_333;
        if !reference.send(&unit, pts)? || child.push(pts, unit)?.is_some() {
            return Err(format!("could not queue picture {index}"));
        }
        let frame = reference.picture()?.ok_or("no reference picture")?;
        let Some(Out::Picture(time, planes)) = child.next(Duration::from_secs(10))? else {
            return Err(format!("missing picture {index}"));
        };
        if time != pts || Some(planes) != frame.planes {
            return Err(format!("wrong timestamp or YUV planes at picture {index}"));
        }
        count += 1;
    }
    child.finish();
    match child.next(Duration::from_secs(10))? {
        Some(Out::Done) => Ok(count),
        _ => Err("missing end of stream".into()),
    }
}

pub fn run(rec: &mut Record) {
    let result = compare_pictures();
    rec.check(format!("decoder timestamps and planes match rav1d: {result:?}"), result == Ok(TINY_PICTURES));
    let result = running(Path::new(PROBE)).and_then(|(mut child, units, n)| {
        std::thread::sleep(Duration::from_millis(200));
        finish(&mut child, units, n)
    });
    rec.check(format!("the probe decodes the test movie: {result:?}"), result == Ok(TINY_PICTURES));
    if !Path::new(PROGRAM).is_file() {
        rec.fail("the test requires a readable decoder executable".into());
        return;
    }
    expect_end(rec, "metadata", PROGRAM, &["sandbox denied file metadata"], &[]);
}
