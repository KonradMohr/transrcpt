use std::collections::HashMap;
use std::hash::Hash;

pub trait PyDisplay {
    fn py_fmt(&self) -> String;
    fn py_repr(&self) -> String {
        self.py_fmt()
    }
}

impl PyDisplay for i64 {
    fn py_fmt(&self) -> String {
        self.to_string()
    }
}

impl PyDisplay for f64 {
    fn py_fmt(&self) -> String {
        if self.fract() == 0.0 && self.is_finite() {
            format!("{:.1}", self)
        } else {
            self.to_string()
        }
    }
}

impl PyDisplay for bool {
    fn py_fmt(&self) -> String {
        if *self {
            "True".to_string()
        } else {
            "False".to_string()
        }
    }
}

impl PyDisplay for String {
    fn py_fmt(&self) -> String {
        self.clone()
    }
    fn py_repr(&self) -> String {
        format!("'{}'", self)
    }
}

impl PyDisplay for &str {
    fn py_fmt(&self) -> String {
        (*self).to_string()
    }
    fn py_repr(&self) -> String {
        format!("'{}'", self)
    }
}

impl PyDisplay for () {
    fn py_fmt(&self) -> String {
        "None".to_string()
    }
}

impl<T: PyDisplay> PyDisplay for Option<T> {
    fn py_fmt(&self) -> String {
        match self {
            Some(v) => v.py_fmt(),
            None => "None".to_string(),
        }
    }
    fn py_repr(&self) -> String {
        match self {
            Some(v) => v.py_repr(),
            None => "None".to_string(),
        }
    }
}

impl<T: PyDisplay> PyDisplay for Vec<T> {
    fn py_fmt(&self) -> String {
        let items: Vec<String> = self.iter().map(|x| x.py_repr()).collect();
        format!("[{}]", items.join(", "))
    }
}

impl<K: PyDisplay, V: PyDisplay> PyDisplay for HashMap<K, V> {
    fn py_fmt(&self) -> String {
        let items: Vec<String> = self
            .iter()
            .map(|(k, v)| format!("{}: {}", k.py_repr(), v.py_repr()))
            .collect();
        format!("{{{}}}", items.join(", "))
    }
}

pub fn py_fmt<T: PyDisplay>(v: &T) -> String {
    v.py_fmt()
}

macro_rules! py_print {
    () => {
        println!();
    };
    ($($arg:expr),+ $(,)?) => {
        {
            let parts: Vec<String> = vec![$(py_fmt(&($arg))),+];
            println!("{}", parts.join(" "));
        }
    };
}

pub trait PyTruthy {
    fn py_truthy(&self) -> bool;
}

impl PyTruthy for bool {
    fn py_truthy(&self) -> bool {
        *self
    }
}
impl PyTruthy for i64 {
    fn py_truthy(&self) -> bool {
        *self != 0
    }
}
impl PyTruthy for f64 {
    fn py_truthy(&self) -> bool {
        *self != 0.0
    }
}
impl PyTruthy for String {
    fn py_truthy(&self) -> bool {
        !self.is_empty()
    }
}
impl<T> PyTruthy for Vec<T> {
    fn py_truthy(&self) -> bool {
        !self.is_empty()
    }
}
impl<K, V> PyTruthy for HashMap<K, V> {
    fn py_truthy(&self) -> bool {
        !self.is_empty()
    }
}
impl<T> PyTruthy for Option<T> {
    fn py_truthy(&self) -> bool {
        self.is_some()
    }
}

pub fn py_truthy<T: PyTruthy>(v: &T) -> bool {
    v.py_truthy()
}

pub trait PyAdd<Rhs = Self> {
    type Output;
    fn py_add(self, rhs: Rhs) -> Self::Output;
}

impl PyAdd for i64 {
    type Output = i64;
    fn py_add(self, rhs: i64) -> i64 {
        self + rhs
    }
}
impl PyAdd for f64 {
    type Output = f64;
    fn py_add(self, rhs: f64) -> f64 {
        self + rhs
    }
}
impl PyAdd for String {
    type Output = String;
    fn py_add(mut self, rhs: String) -> String {
        self.push_str(&rhs);
        self
    }
}
impl<T: Clone> PyAdd for Vec<T> {
    type Output = Vec<T>;
    fn py_add(mut self, mut rhs: Vec<T>) -> Vec<T> {
        self.append(&mut rhs);
        self
    }
}

pub fn py_add<A: PyAdd<B>, B>(a: A, b: B) -> A::Output {
    a.py_add(b)
}

pub trait PyAddAssign<Rhs = Self> {
    fn py_add_assign(&mut self, rhs: Rhs);
}
impl PyAddAssign for i64 {
    fn py_add_assign(&mut self, rhs: i64) {
        *self += rhs;
    }
}
impl PyAddAssign for f64 {
    fn py_add_assign(&mut self, rhs: f64) {
        *self += rhs;
    }
}
impl PyAddAssign for String {
    fn py_add_assign(&mut self, rhs: String) {
        self.push_str(&rhs);
    }
}
impl<T: Clone> PyAddAssign for Vec<T> {
    fn py_add_assign(&mut self, mut rhs: Vec<T>) {
        self.append(&mut rhs);
    }
}
pub fn py_add_assign<A: PyAddAssign<B>, B>(a: &mut A, b: B) {
    a.py_add_assign(b);
}

pub trait PyMul<Rhs = Self> {
    type Output;
    fn py_mul(self, rhs: Rhs) -> Self::Output;
}
impl PyMul<i64> for i64 {
    type Output = i64;
    fn py_mul(self, rhs: i64) -> i64 {
        self * rhs
    }
}
impl PyMul<f64> for f64 {
    type Output = f64;
    fn py_mul(self, rhs: f64) -> f64 {
        self * rhs
    }
}
impl PyMul<i64> for String {
    type Output = String;
    fn py_mul(self, rhs: i64) -> String {
        if rhs <= 0 {
            String::new()
        } else {
            self.repeat(rhs as usize)
        }
    }
}
impl<T: Clone> PyMul<i64> for Vec<T> {
    type Output = Vec<T>;
    fn py_mul(self, rhs: i64) -> Vec<T> {
        if rhs <= 0 {
            Vec::new()
        } else {
            let mut out = Vec::with_capacity(self.len() * rhs as usize);
            for _ in 0..rhs {
                out.extend(self.iter().cloned());
            }
            out
        }
    }
}
pub fn py_mul<A: PyMul<B>, B>(a: A, b: B) -> A::Output {
    a.py_mul(b)
}

pub trait PyTrueDiv<Rhs = Self> {
    type Output;
    fn py_truediv(self, rhs: Rhs) -> Self::Output;
}
impl PyTrueDiv for i64 {
    type Output = f64;
    fn py_truediv(self, rhs: i64) -> f64 {
        (self as f64) / (rhs as f64)
    }
}
impl PyTrueDiv for f64 {
    type Output = f64;
    fn py_truediv(self, rhs: f64) -> f64 {
        self / rhs
    }
}
pub fn py_truediv<A: PyTrueDiv<B>, B>(a: A, b: B) -> A::Output {
    a.py_truediv(b)
}

pub trait PyFloorDiv<Rhs = Self> {
    type Output;
    fn py_floordiv(self, rhs: Rhs) -> Self::Output;
}
impl PyFloorDiv for i64 {
    type Output = i64;
    fn py_floordiv(self, rhs: i64) -> i64 {
        let q = self / rhs;
        let r = self % rhs;
        if r != 0 && ((r < 0) != (rhs < 0)) {
            q - 1
        } else {
            q
        }
    }
}
impl PyFloorDiv for f64 {
    type Output = f64;
    fn py_floordiv(self, rhs: f64) -> f64 {
        (self / rhs).floor()
    }
}
pub fn py_floordiv<A: PyFloorDiv<B>, B>(a: A, b: B) -> A::Output {
    a.py_floordiv(b)
}

pub trait PyMod<Rhs = Self> {
    type Output;
    fn py_mod(self, rhs: Rhs) -> Self::Output;
}
impl PyMod for i64 {
    type Output = i64;
    fn py_mod(self, rhs: i64) -> i64 {
        let r = self % rhs;
        if r != 0 && ((r < 0) != (rhs < 0)) {
            r + rhs
        } else {
            r
        }
    }
}
impl PyMod for f64 {
    type Output = f64;
    fn py_mod(self, rhs: f64) -> f64 {
        let r = self % rhs;
        if r != 0.0 && ((r < 0.0) != (rhs < 0.0)) {
            r + rhs
        } else {
            r
        }
    }
}
pub fn py_mod<A: PyMod<B>, B>(a: A, b: B) -> A::Output {
    a.py_mod(b)
}

pub trait PyPow<Rhs = Self> {
    type Output;
    fn py_pow(self, rhs: Rhs) -> Self::Output;
}
impl PyPow<i64> for i64 {
    type Output = i64;
    fn py_pow(self, rhs: i64) -> i64 {
        self.pow(rhs as u32)
    }
}
impl PyPow<f64> for f64 {
    type Output = f64;
    fn py_pow(self, rhs: f64) -> f64 {
        self.powf(rhs)
    }
}
pub fn py_pow<A: PyPow<B>, B>(a: A, b: B) -> A::Output {
    a.py_pow(b)
}

pub trait PyLen {
    fn py_len(&self) -> i64;
}
impl PyLen for String {
    fn py_len(&self) -> i64 {
        self.chars().count() as i64
    }
}
impl<T> PyLen for Vec<T> {
    fn py_len(&self) -> i64 {
        self.len() as i64
    }
}
impl<K, V> PyLen for HashMap<K, V> {
    fn py_len(&self) -> i64 {
        self.len() as i64
    }
}
pub fn py_len<T: PyLen>(v: &T) -> i64 {
    v.py_len()
}

pub trait PyGet<K> {
    type Output;
    fn py_get(&self, key: K) -> Self::Output;
}
impl<T: Clone> PyGet<i64> for Vec<T> {
    type Output = T;
    fn py_get(&self, idx: i64) -> T {
        let n = self.len() as i64;
        let i = if idx < 0 { n + idx } else { idx };
        self[i as usize].clone()
    }
}
impl PyGet<i64> for String {
    type Output = String;
    fn py_get(&self, idx: i64) -> String {
        let chars: Vec<char> = self.chars().collect();
        let n = chars.len() as i64;
        let i = if idx < 0 { n + idx } else { idx };
        chars[i as usize].to_string()
    }
}
impl<K: Eq + Hash, V: Clone> PyGet<K> for HashMap<K, V> {
    type Output = V;
    fn py_get(&self, key: K) -> V {
        self.get(&key).expect("KeyError").clone()
    }
}
pub fn py_get<C: PyGet<K>, K>(c: &C, key: K) -> C::Output {
    c.py_get(key)
}

pub trait PySet<K, V> {
    fn py_set(&mut self, key: K, val: V);
}
impl<T> PySet<i64, T> for Vec<T> {
    fn py_set(&mut self, idx: i64, val: T) {
        let n = self.len() as i64;
        let i = if idx < 0 { n + idx } else { idx };
        self[i as usize] = val;
    }
}
impl<K: Eq + Hash, V> PySet<K, V> for HashMap<K, V> {
    fn py_set(&mut self, key: K, val: V) {
        self.insert(key, val);
    }
}
pub fn py_set<C: PySet<K, V>, K, V>(c: &mut C, key: K, val: V) {
    c.py_set(key, val);
}

pub trait PySlice {
    fn py_slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Self;
}
fn normalize_slice_bounds(len: i64, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<usize> {
    let mut out = Vec::new();
    if step == 0 {
        panic!("slice step cannot be zero");
    }
    let clamp = |v: i64, lo: i64, hi: i64| v.max(lo).min(hi);
    if step > 0 {
        let mut s = start.unwrap_or(0);
        if s < 0 {
            s += len;
        }
        s = clamp(s, 0, len);
        let mut e = stop.unwrap_or(len);
        if e < 0 {
            e += len;
        }
        e = clamp(e, 0, len);
        let mut i = s;
        while i < e {
            out.push(i as usize);
            i += step;
        }
    } else {
        let mut s = start.unwrap_or(len - 1);
        if s < 0 {
            s += len;
        }
        s = clamp(s, -1, len - 1);
        let mut e = stop.unwrap_or(-len - 1);
        if e < 0 {
            e += len;
        }
        e = clamp(e, -1, len - 1);
        let mut i = s;
        while i > e {
            if i >= 0 && i < len {
                out.push(i as usize);
            }
            i += step;
        }
    }
    out
}
impl<T: Clone> PySlice for Vec<T> {
    fn py_slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Self {
        let indices = normalize_slice_bounds(self.len() as i64, start, stop, step.unwrap_or(1));
        indices.into_iter().map(|i| self[i].clone()).collect()
    }
}
impl PySlice for String {
    fn py_slice(&self, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> Self {
        let chars: Vec<char> = self.chars().collect();
        let indices = normalize_slice_bounds(chars.len() as i64, start, stop, step.unwrap_or(1));
        indices.into_iter().map(|i| chars[i]).collect()
    }
}
pub fn py_slice<T: PySlice>(c: &T, start: Option<i64>, stop: Option<i64>, step: Option<i64>) -> T {
    c.py_slice(start, stop, step)
}

pub trait PyContains<T> {
    fn py_contains(&self, item: &T) -> bool;
}
impl<T: PartialEq> PyContains<T> for Vec<T> {
    fn py_contains(&self, item: &T) -> bool {
        self.contains(item)
    }
}
impl PyContains<String> for String {
    fn py_contains(&self, item: &String) -> bool {
        self.contains(item.as_str())
    }
}
impl<K: Eq + Hash, V> PyContains<K> for HashMap<K, V> {
    fn py_contains(&self, key: &K) -> bool {
        self.contains_key(key)
    }
}
pub fn py_contains<C: PyContains<T>, T>(c: &C, item: &T) -> bool {
    c.py_contains(item)
}

pub trait PyIter {
    type Item;
    fn py_iter(&self) -> Vec<Self::Item>;
}
impl<T: Clone> PyIter for Vec<T> {
    type Item = T;
    fn py_iter(&self) -> Vec<T> {
        self.clone()
    }
}
impl PyIter for String {
    type Item = String;
    fn py_iter(&self) -> Vec<String> {
        self.chars().map(|c| c.to_string()).collect()
    }
}
pub fn py_iter<C: PyIter>(c: &C) -> Vec<C::Item> {
    c.py_iter()
}

pub fn py_range1(stop: i64) -> Vec<i64> {
    (0..stop).collect()
}
pub fn py_range2(start: i64, stop: i64) -> Vec<i64> {
    (start..stop).collect()
}
pub fn py_range3(start: i64, stop: i64, step: i64) -> Vec<i64> {
    let mut out = Vec::new();
    if step > 0 {
        let mut i = start;
        while i < stop {
            out.push(i);
            i += step;
        }
    } else if step < 0 {
        let mut i = start;
        while i > stop {
            out.push(i);
            i += step;
        }
    }
    out
}

pub fn py_split(s: &String, sep: &String) -> Vec<String> {
    s.split(sep.as_str()).map(|p| p.to_string()).collect()
}
pub fn py_join(sep: &String, items: &Vec<String>) -> String {
    items.join(sep.as_str())
}

pub fn py_sum<T: Default + std::ops::Add<Output = T> + Clone>(items: &Vec<T>) -> T {
    let mut acc = T::default();
    for x in items {
        acc = acc + x.clone();
    }
    acc
}

pub fn py_min_vec<T: PartialOrd + Clone>(items: &Vec<T>) -> T {
    let mut best = items[0].clone();
    for x in &items[1..] {
        if x < &best {
            best = x.clone();
        }
    }
    best
}

pub fn py_max_vec<T: PartialOrd + Clone>(items: &Vec<T>) -> T {
    let mut best = items[0].clone();
    for x in &items[1..] {
        if x > &best {
            best = x.clone();
        }
    }
    best
}

pub fn py_min2<T: PartialOrd>(a: T, b: T) -> T {
    if a < b { a } else { b }
}
pub fn py_max2<T: PartialOrd>(a: T, b: T) -> T {
    if a > b { a } else { b }
}

pub trait PyToInt {
    fn py_int(&self) -> i64;
}
impl PyToInt for i64 {
    fn py_int(&self) -> i64 { *self }
}
impl PyToInt for f64 {
    fn py_int(&self) -> i64 { *self as i64 }
}
impl PyToInt for bool {
    fn py_int(&self) -> i64 { if *self { 1 } else { 0 } }
}
impl PyToInt for String {
    fn py_int(&self) -> i64 { self.trim().parse::<i64>().unwrap() }
}
pub fn py_int<T: PyToInt>(v: &T) -> i64 {
    v.py_int()
}

pub trait PyToFloat {
    fn py_float(&self) -> f64;
}
impl PyToFloat for i64 {
    fn py_float(&self) -> f64 { *self as f64 }
}
impl PyToFloat for f64 {
    fn py_float(&self) -> f64 { *self }
}
impl PyToFloat for String {
    fn py_float(&self) -> f64 { self.trim().parse::<f64>().unwrap() }
}
pub fn py_float<T: PyToFloat>(v: &T) -> f64 {
    v.py_float()
}

pub fn py_sorted<T: PartialOrd + Clone>(items: &Vec<T>) -> Vec<T> {
    let mut out = items.clone();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out
}

pub fn py_reversed<T: Clone>(items: &Vec<T>) -> Vec<T> {
    let mut out = items.clone();
    out.reverse();
    out
}
