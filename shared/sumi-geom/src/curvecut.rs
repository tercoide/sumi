//! Dividir y cortar LINEs y POLYLINEs libres (`CurveCut`; las que están sobre una cara se estampan). Dividir en un punto:
//! dos piezas (una cerrada se abre, empezando allí). Cortar entre dos puntos: lo que queda entre ellos se va (en una
//! cerrada, el camino de p1 a p2 en el orden de sus puntos). Los puntos van al lugar más cercano de la curva.
//! Cada una devuelve los puntos nuevos de la curva y, cuando hay dos piezas, los de la segunda (todas abiertas).

use glam::DVec3;

fn nearest(a: &[DVec3], closed: bool, p: DVec3) -> (usize, f64) {
    let n = if closed { a.len() } else { a.len() - 1 };
    let (mut best, mut seg, mut tt) = (f64::MAX, 0, 0.0);
    for i in 0..n {
        let (x, y) = (a[i], a[(i + 1) % a.len()]);
        let ab = y - x;
        let l2 = ab.length_squared();
        if l2 < 1e-24 {
            continue;
        }
        let t = ((p - x).dot(ab) / l2).clamp(0.0, 1.0);
        let d = (p - (x + ab * t)).length();
        if d < best {
            best = d;
            seg = i;
            tt = t;
        }
    }
    (seg, tt)
}

fn at(a: &[DVec3], i: usize, t: f64) -> DVec3 {
    a[i] + (a[(i + 1) % a.len()] - a[i]) * t
}

fn clean(a: Vec<DVec3>) -> Vec<DVec3> {
    let mut b: Vec<DVec3> = Vec::new();
    for p in a {
        if b.last().is_some_and(|l| (*l - p).length() < 1e-9) {
            continue;
        }
        b.push(p);
    }
    b
}

fn fwd(x: f64, s0: f64, n: usize) -> f64 {
    let mut f = x - s0;
    while f < 0.0 {
        f += n as f64;
    }
    while f >= n as f64 {
        f -= n as f64;
    }
    f
}

pub fn divide_at(a: &[DVec3], closed: bool, p: DVec3) -> Result<(Vec<DVec3>, Option<Vec<DVec3>>), String> {
    let (i, t) = nearest(a, closed, p);
    let q = at(a, i, t);
    if !closed && ((i == 0 && t < 1e-9) || (i == a.len() - 2 && t > 1.0 - 1e-9)) {
        return Err("The point is at an end of the curve".into());
    }
    if closed {
        // se abre en q: de q dando la vuelta hasta q
        let mut a1 = vec![q];
        for k in 1..=a.len() {
            if k == a.len() && t > 1.0 - 1e-9 {
                break;
            }
            a1.push(a[(i + k) % a.len()]);
        }
        if t > 1e-9 {
            a1.push(q);
        }
        if (a1[0] - a1[a1.len() - 1]).length() > 1e-9 {
            a1.push(q);
        }
        return Ok((a1, None));
    }
    let mut a1: Vec<DVec3> = a[..=i].to_vec();
    if t > 1e-9 {
        a1.push(q);
    }
    let mut a2 = vec![q];
    for k in i + 1..a.len() {
        if k == i + 1 && t > 1.0 - 1e-9 {
            continue;
        }
        a2.push(a[k]);
    }
    Ok((a1, Some(a2)))
}

pub fn break_between(a: &[DVec3], closed: bool, p1: DVec3, p2: DVec3) -> Result<(Vec<DVec3>, Option<Vec<DVec3>>), String> {
    let (mut i1, mut t1) = nearest(a, closed, p1);
    let (mut i2, mut t2) = nearest(a, closed, p2);
    if i1 as f64 + t1 > i2 as f64 + t2 && !closed {
        std::mem::swap(&mut i1, &mut i2);
        std::mem::swap(&mut t1, &mut t2);
    }
    if ((i1 as f64 + t1) - (i2 as f64 + t2)).abs() < 1e-9 {
        return Err("The two points are the same".into());
    }
    let (q1, q2) = (at(a, i1, t1), at(a, i2, t2));
    if closed {
        let n = a.len();
        let end = fwd(i1 as f64 + t1, i2 as f64 + t2, n);
        let mut a1 = vec![q2];
        for k in i2 + 1..=i2 + n {
            let f = fwd((k % n) as f64, i2 as f64 + t2, n);
            if f > 1e-9 && f < end - 1e-9 {
                a1.push(a[k % n]);
            }
        }
        a1.push(q1);
        return Ok((clean(a1), None));
    }
    let mut a1: Vec<DVec3> = a[..=i1].to_vec();
    a1.push(q1);
    let mut a2 = vec![q2];
    a2.extend(&a[i2 + 1..]);
    let (a1, a2) = (clean(a1), clean(a2));
    match (a1.len() < 2, a2.len() < 2) {
        (true, true) => Err("Nothing would be left".into()),
        (true, false) => Ok((a2, None)),
        (false, true) => Ok((a1, None)),
        (false, false) => Ok((a1, Some(a2))),
    }
}
