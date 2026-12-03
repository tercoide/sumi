//! Prints what the reader took from each DXF, to compare with other readers:
//!   cargo run --release -p s2d-dxf --example dxfsummary -- [--entities] [--warnings] file.dxf ...
//! One line per file: name, layers, line types, text styles, dimension styles, blocks, entities, seconds.
//! `--entities` adds the count of each gender in the Model, `--warnings` the reader's warnings.

use std::collections::BTreeMap;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let by_gender = take_flag(&mut args, "--entities");
    let warnings = take_flag(&mut args, "--warnings");
    let sheets = take_flag(&mut args, "--sheets");
    for path in args {
        let start = std::time::Instant::now();
        let loaded = match s2d_dxf::read_dxf(std::path::Path::new(&path)) {
            Ok(l) => l,
            Err(e) => {
                println!("{path}\tERROR {e}");
                continue;
            }
        };
        let d = &loaded.drawing;
        let entities: usize = d.blocks.values().map(|b| b.entities.len()).sum();
        println!(
            "{path}\tlayers={}\tltypes={}\tstyles={}\tdimstyles={}\tblocks={}\tentities={}\t{:.3}s",
            d.layers.len(),
            d.line_types.len(),
            d.text_styles.len(),
            d.dim_styles.len(),
            d.blocks.len(),
            entities,
            start.elapsed().as_secs_f64()
        );
        if by_gender {
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for e in d.blocks.get("*Model_Space").into_iter().flat_map(|b| b.entities.values()) {
                *count.entry(e.kind.gender()).or_default() += 1;
            }
            for (g, n) in count {
                println!("  model {g}={n}");
            }
        }
        if sheets {
            print_sheets(d);
        }
        if warnings {
            for w in &loaded.warnings {
                println!("  warning: {w}");
            }
        }
    }
}

/// Each sheet (name, tab order, block, limits) and its viewports (id, rectangle, status, scale, pan), sorted.
fn print_sheets(d: &s2d_core::Drawing) {
    let f = |v: f64| format!("{:.6}", v + 0.0);
    let mut lines = Vec::new();
    for s in &d.sheets {
        let lim = s.limits.map_or("-".to_string(), |(a, b)| format!("{} {} {} {}", f(a.x), f(a.y), f(b.x), f(b.y)));
        lines.push(format!("  sheet {}|{}|{}|{}", s.name, s.tab_order, s.block.to_uppercase(), lim));
        for e in d.blocks.get(&s.block).into_iter().flat_map(|b| b.entities.values()) {
            if let s2d_core::EntityKind::Viewport(v) = &e.kind {
                lines.push(format!(
                    "  viewport {}|{}|{} {} {} {}|{}|{} {} {}",
                    s.name, v.id, f(v.min.x), f(v.min.y), f(v.max.x), f(v.max.y), v.status, f(v.scale), f(v.pan.x), f(v.pan.y)
                ));
            }
        }
    }
    lines.sort();
    for l in lines {
        println!("{l}");
    }
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let found = args.iter().any(|a| a == flag);
    args.retain(|a| a != flag);
    found
}
