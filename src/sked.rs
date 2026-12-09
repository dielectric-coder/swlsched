//! Schedule arithmetic and great-circle geometry. Pure functions, no I/O.

/// Result of checking one broadcast time range against the current UTC time.
#[derive(Debug, Clone, PartialEq)]
pub struct OnAir {
    /// Broadcast duration as `HHMM`, or `—` if the range didn't parse.
    pub duration: String,
    pub active: bool,
    /// `◄ ON AIR HHhMM` (remaining) or `→ NEXT HHhMM` (until start), or `—`.
    pub status: String,
    /// Minutes remaining (active) or until start (inactive); 9999 if unparseable.
    pub sort_minutes: u32,
}

pub const UNPARSEABLE: u32 = 9999;

/// Port of `compute_on_air`: `range` is `HHMM-HHMM`, `now` is `HHMM` as an integer.
pub fn compute_on_air(range: &str, now: u32) -> OnAir {
    let bad = || OnAir {
        duration: "—".into(),
        active: false,
        status: "—".into(),
        sort_minutes: UNPARSEABLE,
    };
    let Some((s, e)) = range.split_once('-') else {
        return bad();
    };
    let (Ok(start), Ok(end)) = (s.trim().parse::<u32>(), e.trim().parse::<u32>()) else {
        return bad();
    };

    let mins = |hhmm: u32| (hhmm / 100) * 60 + hhmm % 100;
    let (start_m, end_m, cur_m) = (mins(start), mins(end), mins(now));

    let mut dur = end_m as i32 - start_m as i32;
    let active = if dur < 0 {
        dur += 24 * 60;
        now >= start || now < end
    } else {
        start <= now && now < end
    };
    let duration = format!("{:02}{:02}", dur / 60, dur % 60);

    if !active {
        let mut sta = start_m;
        if sta <= cur_m {
            sta += 24 * 60;
        }
        let until = sta - cur_m;
        return OnAir {
            duration,
            active: false,
            status: format!("→ NEXT {:02}h{:02}", until / 60, until % 60),
            sort_minutes: until,
        };
    }

    let mut end_t = end_m;
    if end_t <= cur_m {
        end_t += 24 * 60;
    }
    let remain = end_t - cur_m;
    OnAir {
        duration,
        active: true,
        status: format!("◄ ON AIR {:02}h{:02}", remain / 60, remain % 60),
        sort_minutes: remain,
    }
}

const EARTH_R_KM: f64 = 6371.0;

/// Great-circle distance in km.
pub fn haversine(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    EARTH_R_KM * 2.0 * a.sqrt().atan2((1.0 - a).sqrt())
}

/// Initial bearing in degrees [0, 360) from point 1 to point 2.
pub fn bearing(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dlon = (lon2 - lon1).to_radians();
    let x = dlon.sin() * p2.cos();
    let y = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dlon.cos();
    (x.atan2(y).to_degrees() + 360.0) % 360.0
}

/// 8-point compass label for a bearing.
pub fn compass_label(deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    DIRS[((deg / 45.0).round() as usize) % 8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_range_active() {
        let r = compute_on_air("1000-1200", 1130);
        assert!(r.active);
        assert_eq!(r.duration, "0200");
        assert_eq!(r.status, "◄ ON AIR 00h30");
        assert_eq!(r.sort_minutes, 30);
    }

    #[test]
    fn normal_range_next() {
        let r = compute_on_air("1000-1200", 1200);
        assert!(!r.active);
        assert_eq!(r.status, "→ NEXT 22h00");
    }

    #[test]
    fn midnight_crossing() {
        let r = compute_on_air("2300-0100", 30);
        assert!(r.active);
        assert_eq!(r.duration, "0200");
        assert_eq!(r.sort_minutes, 30);
        assert!(compute_on_air("2300-0100", 2330).active);
        assert!(!compute_on_air("2300-0100", 100).active);
    }

    #[test]
    fn all_day() {
        let r = compute_on_air("0000-2400", 1234);
        assert!(r.active);
        assert_eq!(r.duration, "2400");
    }

    #[test]
    fn unparseable() {
        assert_eq!(compute_on_air("irregular", 0).sort_minutes, UNPARSEABLE);
        assert_eq!(compute_on_air("ab-cd", 0).status, "—");
    }

    #[test]
    fn geometry() {
        // Montreal → Paris ≈ 5500 km, bearing ≈ 057° NE (matches the Python tool)
        let d = haversine(45.5017, -73.5673, 48.8566, 2.3522);
        assert!((d - 5525.0).abs() < 30.0, "{d}");
        let b = bearing(45.5017, -73.5673, 48.8566, 2.3522);
        assert!((b - 57.05).abs() < 0.01, "{b}");
        assert_eq!(compass_label(b), "NE");
        assert_eq!(compass_label(359.0), "N");
    }
}
