
    #[test]
    #[ignore = "diagnostic: reports estuary water coverage, prints only"]
    fn estuary_probe() {
        let w = island();
        let pts: &[(&str, f32, f32)] = &[
            ("Derwent @ Bridgewater", 147.2320, -42.7430),
            ("Derwent @ Berriedale", 147.2560, -42.8200),
            ("Derwent @ Tasman Bridge", 147.3430, -42.8640),
            ("Derwent @ Sandy Bay", 147.3450, -42.9000),
            ("Macquarie Hbr mid", 145.4000, -42.3000),
            ("Macquarie Hbr @ Strahan", 145.3400, -42.1700),
            ("Port Davey Bramble Cove", 145.9300, -43.3300),
            ("Bathurst Harbour", 146.1875, -43.3597),
        ];
        for (name, lon, lat) in pts {
            let (cx, cy) = tasmania::tile_of_lonlat(*lon, *lat);
            let here = w.get(cx, cy).map(|t| t.terrain);
            let mut wet = 0;
            let mut n = 0;
            for dy in -3..=3 {
                for dx in -3..=3 {
                    n += 1;
                    if w.get(cx + dx, cy + dy).is_some_and(|t| t.terrain == Terrain::Water) {
                        wet += 1;
                    }
                }
            }
            println!("{name:28} centre={here:?} wet {wet}/{n}");
        }
    }
