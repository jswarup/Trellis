// exprrepos/intern.rs ----------------------------------------------------------------------------
//! Structural hashing and equality helpers for expression interning inside `ExprRepos`.

use super::*;

fn FnvMixBytes(mut h: u64, bytes: &[u8]) -> u64
{
    let mut i = 0usize;
    while i < bytes.len()
    {
        h ^= u64::from(bytes[i]);
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    return h;
}

// Mix a u32 value into the FNV hash
#[inline]
fn FnvMixU32(h: u64, v: u32) -> u64
{
    return FnvMixBytes(h, &v.to_le_bytes());
}

// Hash poly view
fn HashPolyView(mut h: u64, tag: u8, poly: &PolyView<'_>) -> u64
{
    h = FnvMixBytes(h, &[tag]);
    h = FnvMixU32(h, poly.CommonSize());
    h = FnvMixU32(h, poly.SizeChild());
    let mut i = 0u32;
    while i < poly.SizeChild()
    {
        h = FnvMixU32(h, poly.Child(i));
        i += 1;
    }
    return h;
}

// Hash expression view
pub(super) fn HashExprView(view: &ExprView<'_>) -> u64
{
    let h = 0xcbf29ce484222325u64;
    return match view
    {
        ExprView::Real(v) =>
        {
            let h = FnvMixBytes(h, &[0]);
            FnvMixBytes(h, &v.to_bits().to_le_bytes())
        }
        ExprView::Var(varId) =>
        {
            let h = FnvMixBytes(h, &[1]);
            FnvMixU32(h, *varId)
        }
        ExprView::Sum(poly) => HashPolyView(h, 2, poly),
        ExprView::Prod(poly) => HashPolyView(h, 3, poly),
        ExprView::Pow(poly) => HashPolyView(h, 4, poly),
        ExprView::Func { name, arg } =>
        {
            let h = FnvMixBytes(h, &[5]);
            let h = FnvMixU32(h, name.len() as u32);
            let h = FnvMixBytes(h, name.as_bytes());
            FnvMixU32(h, *arg)
        }
        ExprView::Logic { op, left, right } =>
        {
            let h = FnvMixBytes(h, &[6, *op as u8]);
            let h = FnvMixU32(h, *left);
            FnvMixU32(h, *right)
        }
        ExprView::Cond { condition, ifTrue, ifFalse } =>
        {
            let h = FnvMixBytes(h, &[7]);
            let h = FnvMixU32(h, *condition);
            let h = FnvMixU32(h, *ifTrue);
            FnvMixU32(h, *ifFalse)
        }
    };
}

// Poly views equal
fn PolyViewsEqual(a: &PolyView<'_>, b: &PolyView<'_>) -> bool
{
    if a.CommonSize() != b.CommonSize() || a.SizeChild() != b.SizeChild()
    {
        return false;
    }
    let mut i = 0u32;
    while i < a.SizeChild()
    {
        if a.Child(i) != b.Child(i)
        {
            return false;
        }
        i += 1;
    }
    return true;
}

// Expression views structurally equal
pub(super) fn ExprViewsStructurallyEqual(a: &ExprView<'_>, b: &ExprView<'_>) -> bool
{
    return match (a, b)
    {
        (ExprView::Real(x), ExprView::Real(y)) => x.to_bits() == y.to_bits(),
        (ExprView::Var(x), ExprView::Var(y)) => x == y,
        (ExprView::Sum(x), ExprView::Sum(y))
        | (ExprView::Prod(x), ExprView::Prod(y))
        | (ExprView::Pow(x), ExprView::Pow(y)) => PolyViewsEqual(x, y),
        (ExprView::Func { name: na, arg: aa }, ExprView::Func { name: nb, arg: ab }) =>
        {
            na == nb && aa == ab
        }
        (
            ExprView::Logic { op: oa, left: la, right: ra },
            ExprView::Logic { op: ob, left: lb, right: rb },
        ) => oa == ob && la == lb && ra == rb,
        (
            ExprView::Cond { condition: ca, ifTrue: ta, ifFalse: fa },
            ExprView::Cond { condition: cb, ifTrue: tb, ifFalse: fb },
        ) => ca == cb && ta == tb && fa == fb,
        _ => false,
    };
}

//-------------------------------------------------------------------------------------------------
