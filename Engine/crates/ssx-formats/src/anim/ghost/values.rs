use ssx_core::MAX_GHOST_COORDINATE;

use super::{GMPY, GhostFile, POSI, SCOR};

// PORT(choice): a replay whose values the recorder never writes is refused whole, as a file that does not read (no
// racer of it, logged): the recorder writes the race clock from 0 and the rider's finite pose (all 727 disc ghosts:
// times 0 … 314.17 s, every value finite), and the RiderNet service refuses the same on upload (its `check_samples`).
// The console played what it loaded: a NaN or +∞ time stopped its feed's scan for good (`fcmpu` at 0x824B601C, `ble` at
// 0x824B6020), so the racer never finished; times of both signs past ±1.7e38 make the ring's `next − prev` ∞, whose
// refined reciprocal is NaN (0·∞ in the Newton step, 0x82C65424…0x82C65450); a NaN or ∞ trajectory became the racer's
// position, which the port's grinding player's time scale turned into a panic (rnhostile10, finding 1).
pub fn check_ghost_values(file: &GhostFile) -> Result<(), String> {
    let far = |c: &f32| !c.is_finite() || c.abs() > MAX_GHOST_COORDINATE;
    for s in &file.streams {
        if let Some((k, t)) = s.times.iter().enumerate().find(|(_, t)| !t.is_finite() || **t < 0.0) {
            let tag = String::from_utf8_lossy(&s.tag);
            let tag = ssx_core::text::quoted(&tag);
            return Err(format!("a sample time is {t} ({tag} sample {k}): the recorder writes seconds from 0"));
        }
    }
    if file.stream(POSI).is_some() {
        let positions = file.positions().map_err(|e| e.to_string())?;
        if let Some((k, p)) = positions.iter().enumerate().find(|(_, p)| p.iter().any(far)) {
            return Err(format!(
                "a sample position is {p:?} (sample {k}): finite and within ±{MAX_GHOST_COORDINATE} m"
            ));
        }
    }
    if file.stream(SCOR).is_some() {
        let scores = file.scores().map_err(|e| e.to_string())?;
        if let Some((k, v)) = scores.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(format!("a sample's points are {v} (sample {k})"));
        }
    }
    if file.stream(GMPY).is_some() {
        for (k, b) in file.poses().map_err(|e| e.to_string())?.iter().enumerate() {
            if b.trajectory_position.iter().any(far) || b.trajectory_rotation.iter().any(|c| !c.is_finite()) {
                return Err(format!(
                    "a pose block's trajectory is {:?} at {:?} (sample {k}): finite and within ±{MAX_GHOST_COORDINATE} m",
                    b.trajectory_rotation, b.trajectory_position
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{POSE_BLOCK_SIZE, PoseBlock, RECORDER_BUILD, RECORDER_STREAMS, UserHeader};
    use super::*;

    fn recording(
        edit: impl FnOnce(&mut [f32], &mut [[f32; 3]], &mut [[f32; 3]], &mut [[f32; 4]], &mut [f32]),
    ) -> GhostFile {
        let mut times: Vec<f32> = (0..10u8).map(|k| f32::from(k) / 3.0).collect();
        let mut posi: Vec<[f32; 3]> = (0..10u8).map(|k| [1.0, 2.0, f32::from(k)]).collect();
        let (mut traj, mut rot, mut points) = (posi.clone(), vec![[0.0, 0.0, 0.0, 1.0]; 10], vec![0.0; 10]);
        edit(&mut times, &mut posi, &mut traj, &mut rot, &mut points);
        let header = UserHeader { gamertag: "Probe".into(), gear_flags: 0, score: 1, build: RECORDER_BUILD };
        let mut f = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
        for k in 0..10 {
            let mut b = PoseBlock::parse(&[0; POSE_BLOCK_SIZE]).unwrap();
            (b.trajectory_rotation, b.trajectory_position, b.pose_weight) = (rot[k], traj[k], 1.0);
            let p: Vec<u8> = posi[k].iter().flat_map(|c| c.to_be_bytes()).collect();
            assert!(f.streams[0].push(times[k], &p));
            assert!(f.streams[1].push(times[k], &b.to_bytes()));
            assert!(f.streams[2].push(times[k], &points[k].to_be_bytes()));
        }
        f
    }

    #[test]
    fn values_the_recorder_never_writes_are_refused() {
        assert_eq!(MAX_GHOST_COORDINATE, 262_144.0);
        let m = MAX_GHOST_COORDINATE;
        let beyond = f32::from_bits(m.to_bits() + 1);
        assert_eq!(check_ghost_values(&recording(|_, _, _, _, _| {})), Ok(()));
        let edge = recording(|t, p, tr, r, _| (t[0], p[1], tr[2], r[3]) = (-0.0, [m, -m, m], [-m; 3], [f32::MAX; 4]));
        assert_eq!(check_ghost_values(&edge), Ok(()));
        let refused = [
            ("a sample time is NaN (\"POSI\" sample 3)", recording(|t, _, _, _, _| t[3] = f32::NAN)),
            ("a sample time is -1", recording(|t, _, _, _, _| t[0] = -1.0)),
            ("a sample position is", recording(|_, p, _, _, _| p[4][1] = f32::INFINITY)),
            ("a sample position is", recording(|_, p, _, _, _| p[4][2] = -beyond)),
            ("a sample's points are NaN (sample 2)", recording(|_, _, _, _, s| s[2] = f32::NAN)),
            ("a pose block's trajectory is", recording(|_, _, tr, _, _| tr[6] = [f32::NAN; 3])),
            ("a pose block's trajectory is", recording(|_, _, tr, _, _| tr[6][0] = beyond)),
            ("a pose block's trajectory is", recording(|_, _, _, r, _| r[1][0] = f32::NEG_INFINITY)),
        ];
        for (why, file) in refused {
            let e = check_ghost_values(&file).expect_err(why);
            assert!(e.contains(why), "{why}: {e}");
        }
    }
}
