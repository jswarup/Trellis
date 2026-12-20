// _tests.rs ------------------------------------------------------------------------------------------------------
use crate::flux::{FieldImp, FixedStream, IFluxExportSource};
use crate::fresco::{
    CondExpr, DifferentiateVector, EvalError, ExprGrammar, ExprParseCtx, ExprRepos, FuncExpr,
    ITermNode, Jacobian, LogicExpr, LogicOp, PowExpr, ProdExpr, RealExpr, ShapeError, SumExpr,
    TensorExpr, TensorShape, VarAttrib, VarExpr, VarKind,
};
use crate::shard::{JsonGrammar, JsonParseCtx, Parser};
use crate::silo::{Arr, USeg};
use crate::{TermTree, jeeves_assert, jeeves_assert_eq, jeeves_test};

// Fresco component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

jeeves_test!(
             Fresco,
             ExpressionViewsDriveAlgorithmsWithoutCloningNodes,
             |ctx| {
                 use crate::fresco::{
                     BaseExpr, CanonicalPolynomial, Differentiate, ExprView, PolyView,
                 };
                 use crate::silo::Buff;

                 /// Read-only constant-expression fixture for the borrowed expression contract.
                 struct ConstantView
    {
                     _Value: f64,
                 }
                 crate::ImplFluxExportSource!(ConstantView, _Value);
                 impl BaseExpr for ConstantView
                 {
        // Clone the value behind its boxed interface
        fn CloneBox(&self) -> Box<dyn BaseExpr>
        {
            panic!("Inspection must not clone nodes");
        }
        fn Any(&self) -> &dyn core::any::Any { return self; }
        fn View(&self) -> Option<ExprView<'_>> { return Some(ExprView::Real(self._Value)); }
    }

                 /// Read-only sum-expression fixture for the borrowed expression contract.
                 struct SumView
    {
                     _Children: Buff<u32>,
                     _CoSize:   u32,
                 }
                 crate::ImplFluxExportSource!(SumView, _Children, _CoSize);
                 impl BaseExpr for SumView
                 {
        // Clone the value behind its boxed interface
        fn CloneBox(&self) -> Box<dyn BaseExpr>
        {
            panic!("Inspection must not clone nodes");
        }
        fn Any(&self) -> &dyn core::any::Any { return self; }
        fn View(&self) -> Option<ExprView<'_>>
        {
            return Some(ExprView::Sum(PolyView::FromParts(self._Children.Arr(), self._CoSize)));
        }
    }

                 let mut repos = ExprRepos::New();
                 let x = repos.VarCreate("x".into(), true);
                 let varIndex = repos.TryAt::<VarExpr>(x).unwrap().VarIndex();
                 let two = repos.Store(Box::new(ConstantView { _Value: 2.0 }));
                 let difference = repos.Store(Box::new(SumView { _Children: crate::Buff![x, two],
                                                                 _CoSize:   1, }));
                 let power = repos.PowerCreate(x, two);
                 let bindings = [5.0];
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(difference, Arr::from(&bindings)).unwrap(),
                                   3.0);
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(power, Arr::from(&bindings)).unwrap(),
                                   25.0);

                 let polynomial = CanonicalPolynomial::FromExpr(&repos, difference).unwrap();
                 let normalized = polynomial.ToExpr(&mut repos);
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(normalized, Arr::from(&bindings)).unwrap(),
                                   3.0);
                 let polynomial = CanonicalPolynomial::FromExpr(&repos, power).unwrap();
                 let normalized = polynomial.ToExpr(&mut repos);
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(normalized, Arr::from(&bindings)).unwrap(),
                                   25.0);

                 let derivative = Differentiate(&mut repos, difference, varIndex).unwrap();
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(derivative, Arr::from(&bindings)).unwrap(),
                                   1.0);
                 let derivative = Differentiate(&mut repos, power, varIndex).unwrap();
                 jeeves_assert_eq!(ctx,
                                   repos.Evaluate(derivative, Arr::from(&bindings)).unwrap(),
                                   10.0);
             }
);

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExpressionInspectionFailuresRemainFallible, |ctx| {
    use crate::fresco::{BaseExpr, CanonicalPolynomial, Differentiate, ExprReadError};
    use crate::silo::Buff;

    /// Extension-expression fixture whose semantics are intentionally unavailable to the evaluator.
    struct OpaqueExpr
    {
        _Value: f64,
    }
    crate::ImplFluxExportSource!(OpaqueExpr, _Value);
    impl BaseExpr for OpaqueExpr
    {
        // Clone the value behind its boxed interface
        fn CloneBox(&self) -> Box<dyn BaseExpr>
        {
            panic!("Rejected nodes must not be cloned");
        }
        fn Any(&self) -> &dyn core::any::Any { return self; }
    }

    let mut repos = ExprRepos::New();
    let opaque = repos.Store(Box::new(OpaqueExpr { _Value: 0.0 }));
    let malformed = repos.Store(Box::new(PowExpr::New(Buff::New(), 0)));
    let count = repos.Size();
    jeeves_assert!(ctx,
                   matches!( repos.Inspect( opaque), Err( ExprReadError::UnsupportedNode( id)) if id == opaque));
    jeeves_assert!(ctx,
                   matches!(repos.Inspect(u32::MAX),
                            Err(ExprReadError::InvalidId(u32::MAX))));
    jeeves_assert_eq!(ctx,
                      repos.Evaluate(opaque, Arr::Empty()),
                      Err(EvalError::UnsupportedNode(opaque)));
    jeeves_assert_eq!(ctx,
                      repos.Evaluate(u32::MAX, Arr::Empty()),
                      Err(EvalError::InvalidNode(u32::MAX)));
    jeeves_assert!(ctx, CanonicalPolynomial::FromExpr(&repos, opaque).is_err());
    jeeves_assert!(ctx,
                   CanonicalPolynomial::FromExpr(&repos, malformed).is_err());
    jeeves_assert!(ctx, Differentiate(&mut repos, opaque, 0).is_err());
    jeeves_assert!(ctx, Differentiate(&mut repos, malformed, 0).is_err());
    jeeves_assert_eq!(ctx, repos.Size(), count);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExprReposStoresExpressions, |ctx| {
    let mut repos = ExprRepos::New();
    let variable = repos.VarCreate("test".to_string(), false);
    let real = repos.RealCreate(2.0);
    let sum = repos.AddCreate(variable, real);
    jeeves_assert_eq!(ctx, repos.SzVar(), 1);
    jeeves_assert_eq!(ctx, repos.Size(), 3);
    jeeves_assert_eq!(ctx, repos.VarNameAt(0u32), "test");
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(variable).VarIndex(), 0);
    jeeves_assert_eq!(ctx, repos.At::<SumExpr>(sum).Poly().SizeChild(), 2);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TermTreeLowersAssociativeSum, |ctx| {
    let tree = TermTree!("a" + "b" + "c");
    let mut repos = ExprRepos::New();
    let root = repos.PostTermTree(&tree);
    let expression = repos.At::<SumExpr>(root);
    jeeves_assert_eq!(ctx, tree.ChildrenCount(), 2);
    jeeves_assert_eq!(ctx, expression.Poly().SizeChild(), 3);
    jeeves_assert_eq!(ctx, expression.Poly().CommonSize(), 3);
    jeeves_assert!(ctx, !expression.Poly().IsFlip(0));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco,
             LowersAllTermOperatorsAndExportsTypedExpressions,
             |ctx| {
                 let mut repos = ExprRepos::New();
                 let diff = repos.PostTermTree(&TermTree!("a" - "b"));
                 let div = repos.PostTermTree(&TermTree!("c" / "d"));
                 let pow = repos.PostTermTree(&TermTree!("e" ^ "f"));
                 let json = format!("{}", &repos as &dyn IFluxExportSource);
                 jeeves_assert_eq!(ctx, repos.At::<SumExpr>(diff).Poly().CommonSize(), 1);
                 jeeves_assert_eq!(ctx, repos.At::<ProdExpr>(div).Poly().CommonSize(), 1);
                 jeeves_assert_eq!(ctx, repos.At::<PowExpr>(pow).Poly().CommonSize(), 1);
                 jeeves_assert!(ctx, json.contains("\"Type\": \"PowExpr\""));
                 jeeves_assert!(ctx, json.contains("\"Type\": \"VarExpr\""));
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, VarCreateIdentifierReuseAndSerialization, |ctx| {
    let mut repos = ExprRepos::New();
    let x0 = repos.VarCreate("x".to_string(), false);
    let x1 = repos.VarCreate("x".to_string(), true);
    let x2 = repos.VarCreate("x".to_string(), false);
    let y0 = repos.VarCreate("y".to_string(), true);
    let y1 = repos.VarCreate("y".to_string(), true);

    jeeves_assert_eq!(ctx, repos.SzVar(), 3);
    jeeves_assert_eq!(ctx, repos.Size(), 5);
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(x0).VarIndex(), 0);
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(x1).VarIndex(), 0);
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(x2).VarIndex(), 1);
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(y0).VarIndex(), 2);
    jeeves_assert_eq!(ctx, repos.At::<VarExpr>(y1).VarIndex(), 2);

    let json = format!("{}", &repos as &dyn IFluxExportSource);
    jeeves_assert!(ctx, json.contains("\"_VarIndex\": 0"));
    jeeves_assert!(ctx, json.contains("\"_VarIndex\": 1"));
    jeeves_assert!(ctx, json.contains("\"_VarIndex\": 2"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExprShardParsesElmerCppExpressions, |ctx| {
    let testStrings = ["3.287e-6*8.428031e/0.1",
                       "(176.082676677973*16.666666667/1e+29*7.59276562252209e+29*1.25472101253359*1.05010931826836*10)*0.9360247712085881/100*6.9276553029*0.9952257667",
                       "(176.082676677973*16.666666667/10000000000000000000000000000000*7.59276562252209e+29*1.25472101253359*1.05010931826836*10)*0.9360247712085881/100*6.9276553029*0.9952257667",
                       "10000000000000000000000000000000",
                       "if ((XX>=YY) > (XX<=ZZ)) (YY) else (XX)",
                       "((XX>=YY) > (XX<=ZZ))",
                       "if (XX<YY)  (0) else (if ((XX>=YY) and (XX<=ZZ)) YY else XX)",
                       "if ( this > that) ( doThis) else ( doThat)",
                       "5.0",
                       "5.0 * x* y + 2 *x^5",
                       "if ( this) ( doThis) else ( doThat)",
                       "if ((VFact*150) > 1)  (0.1) else (1)",
                       "if ((RFact*150)> 1)(if (RFact>0)(RFact*150)else (1))else (1)",
                       "if ((fip1) > 0) (if ((fip1*200)>2) (fip1*200) else (2)) else (1)",
                       "if((VFact*150)> 1) (0.6)else (1)",
                       "if((VFact*150)> 1)(if(VFact>0)(VFact*150)else (1))else (1)",
                       "if((VFact*120)> 1)(if(VFact>0)(VFact*120)else (1))else (1)",
                       "if (X<T) (0) else (if ((X>=T) and (X<=M)) ((1/(M-T))*(((X-T)^3)+(X-T))) else ((((1/(M-T))*(((M-T)^3)+(X-T)))*M)/X))",
                       "((if(esw=1)((((((lecdi*100*lcyt)/hdac)))/tp53))else((((((lecdi*lcyt)/hdac)))/tp53))))",
                       "2 +4 -5*X^-2 +8 -7 +9 /X^3*X -5 *X^3 -7",
                       "log(hep.conc/hep.x)",
                       "log( x)",
                       "1+(ifn.conc/ki_pias)",
                       "(((((((((((((((((((((((((((((((((((((((((((((((((((((((ksumo*s100)*icf)*tchf)*vhl)*map7)*rps)*nlk)*cdk)*rb1)*mta1)*usp7)/cops5)*usp42)*fhit)/rbbp6)*phf20)*rybp)/aurka)/aurkb)*pten)*gtse1)*uchl1)*atf3)*prkdc)*pin1)*numb)/ptk2)*hexim1)/nr3c1)*tsc22)/mif)/nedd8)/s100b)*btk)*pml)*no_n)*rps14)*rpl26)*hey1)*rps3)*rpl22)*rpl11)*npm1)*rpl5)*rrna)/psme3)/ube2)*abl1)/cdk5)*lats2)/csnk))/rnf2)*usf1)/grk5)",
                       "((((nfkb+1.0E)-20)/(((((nfkb+fos_jun)+nfe2)+tfap)+1.0E)-20))*100)",
                       "(kcat*pi3k.conc)*ifng.vcyt",
                       "if (X<T) (X) else (T)",
                       "(((((((1E-8)*28232636.928289104/1.12)*3.04*1.01*1.07*1.83063494099437)*0.930242843470181*1.02*1.02)*0.8367964753841665/1.288470e*1.05)*1)*0.9912028347)*0.9764265867514584",
                       "{((if (mut.kras>0) (0.05/tora/adag) else (1)))}",
                       "((dusp6+1e-18)/(ppp2+dusp6+1e-18))*100",
                       "((((1/(Z-Y))*(((Z-Y)^3)+(Z-Y)))*Z)/X)",
                       "(5.0)",
                       "((a*150)> 1)"];

    USeg::FromLen(testStrings.len() as u32).Traverse(|idx| {
                                               let exprStr = testStrings[idx as usize];
                                               let mut repos = ExprRepos::New();
                                               let res = repos.ParseExpr(exprStr);
                                               jeeves_assert!(ctx,
                                                              res.is_ok(),
                                                              format!("Failed parsing: {}",
                                                                      exprStr));
                                               let token = res.unwrap();
                                               jeeves_assert!(ctx, token != u32::MAX);
                                           });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExprShardAstVerification, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Conditional parsing
    let condTok = repos.ParseExpr("if (X < T) (X) else (T)").unwrap();
    let condExpr = repos.At::<CondExpr>(condTok);
    let cmpExpr = repos.At::<LogicExpr>(condExpr.Cond());
    jeeves_assert_eq!(ctx, cmpExpr.Op(), LogicOp::Lt);
    jeeves_assert_eq!(ctx,
                      repos.VarNameAt(repos.At::<VarExpr>(condExpr.IfTrue()).VarIndex()),
                      "X");
    jeeves_assert_eq!(ctx,
                      repos.VarNameAt(repos.At::<VarExpr>(condExpr.IfFalse()).VarIndex()),
                      "T");

    // 2. Logic AND / OR
    let andTok = repos.ParseExpr("A and B").unwrap();
    let andExpr = repos.At::<LogicExpr>(andTok);
    jeeves_assert_eq!(ctx, andExpr.Op(), LogicOp::And);

    let orTok = repos.ParseExpr("A or B").unwrap();
    let orExpr = repos.At::<LogicExpr>(orTok);
    jeeves_assert_eq!(ctx, orExpr.Op(), LogicOp::Or);

    // 3. Comparison equality with = and ==
    let eqTok1 = repos.ParseExpr("X == Y").unwrap();
    jeeves_assert_eq!(ctx, repos.At::<LogicExpr>(eqTok1).Op(), LogicOp::Eq);
    let eqTok2 = repos.ParseExpr("X = Y").unwrap();
    jeeves_assert_eq!(ctx, repos.At::<LogicExpr>(eqTok2).Op(), LogicOp::Eq);

    // 4. Function call
    let fnTok = repos.ParseExpr("log( x)").unwrap();
    let fnExpr = repos.At::<FuncExpr>(fnTok);
    jeeves_assert_eq!(ctx, fnExpr.Name(), "log");
    jeeves_assert_eq!(ctx,
                      repos.VarNameAt(repos.At::<VarExpr>(fnExpr.Arg()).VarIndex()),
                      "x");

    // 5. Scientific notation with trailing e
    let trailTok = repos.ParseExpr("8.428031e").unwrap();
    let realExpr = repos.At::<RealExpr>(trailTok);
    jeeves_assert!(ctx, (realExpr.Value() - 8.428031).abs() < 1e-6);

    // 6. Large number
    let largeTok = repos.ParseExpr("10000000000000000000000000000000").unwrap();
    let largeReal = repos.At::<RealExpr>(largeTok);
    jeeves_assert!(ctx, largeReal.Value() > 1e30);

    // 7. Serialization includes new node types
    let json = format!("{}", &repos as &dyn IFluxExportSource);
    jeeves_assert!(ctx, json.contains("\"Type\": \"CondExpr\""));
    jeeves_assert!(ctx, json.contains("\"Type\": \"LogicExpr\""));
    jeeves_assert!(ctx, json.contains("\"Type\": \"FuncExpr\""));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, NonAssociativeLoweringParityPropagation, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Additive parity: a - (b - c) => a + c - b
    let tree1 = TermTree!("a" - ("b" - "c"));
    let sumTok1 = repos.PostTermTree(&tree1);
    let sumExpr1 = repos.At::<SumExpr>(sumTok1);
    jeeves_assert_eq!(ctx, sumExpr1.Poly().CommonSize(), 2);
    jeeves_assert_eq!(ctx, sumExpr1.Poly().SizeChild(), 3);
    let c0 = repos.At::<VarExpr>(sumExpr1.Poly().Child(0)).VarIndex();
    let c1 = repos.At::<VarExpr>(sumExpr1.Poly().Child(1)).VarIndex();
    let c2 = repos.At::<VarExpr>(sumExpr1.Poly().Child(2)).VarIndex();
    jeeves_assert_eq!(ctx, repos.VarNameAt(c0), "a");
    jeeves_assert_eq!(ctx, repos.VarNameAt(c1), "c");
    jeeves_assert_eq!(ctx, repos.VarNameAt(c2), "b");

    // 2. Additive parity: (a - b) - c => a - b - c
    let tree2 = TermTree!(("a" - "b") - "c");
    let sumTok2 = repos.PostTermTree(&tree2);
    let sumExpr2 = repos.At::<SumExpr>(sumTok2);
    jeeves_assert_eq!(ctx, sumExpr2.Poly().CommonSize(), 1);
    jeeves_assert_eq!(ctx, sumExpr2.Poly().SizeChild(), 3);
    let d0 = repos.At::<VarExpr>(sumExpr2.Poly().Child(0)).VarIndex();
    let d1 = repos.At::<VarExpr>(sumExpr2.Poly().Child(1)).VarIndex();
    let d2 = repos.At::<VarExpr>(sumExpr2.Poly().Child(2)).VarIndex();
    jeeves_assert_eq!(ctx, repos.VarNameAt(d0), "a");
    jeeves_assert_eq!(ctx, repos.VarNameAt(d1), "b");
    jeeves_assert_eq!(ctx, repos.VarNameAt(d2), "c");

    // 3. Multiplicative parity: a / (b / c) => (a * c) / b
    let ptree1 = TermTree!("a" / ("b" / "c"));
    let prodTok1 = repos.PostTermTree(&ptree1);
    let prodExpr1 = repos.At::<ProdExpr>(prodTok1);
    jeeves_assert_eq!(ctx, prodExpr1.Poly().CommonSize(), 2);
    jeeves_assert_eq!(ctx, prodExpr1.Poly().SizeChild(), 3);
    let pc0 = repos.At::<VarExpr>(prodExpr1.Poly().Child(0)).VarIndex();
    let pc1 = repos.At::<VarExpr>(prodExpr1.Poly().Child(1)).VarIndex();
    let pc2 = repos.At::<VarExpr>(prodExpr1.Poly().Child(2)).VarIndex();
    jeeves_assert_eq!(ctx, repos.VarNameAt(pc0), "a");
    jeeves_assert_eq!(ctx, repos.VarNameAt(pc1), "c");
    jeeves_assert_eq!(ctx, repos.VarNameAt(pc2), "b");

    // 4. Multiplicative parity: (a / b) / c => a / (b * c)
    let ptree2 = TermTree!(("a" / "b") / "c");
    let prodTok2 = repos.PostTermTree(&ptree2);
    let prodExpr2 = repos.At::<ProdExpr>(prodTok2);
    jeeves_assert_eq!(ctx, prodExpr2.Poly().CommonSize(), 1);
    jeeves_assert_eq!(ctx, prodExpr2.Poly().SizeChild(), 3);

    // 5. Exponentiation strictly binary: (a ^ b) ^ c
    let powTree = TermTree!(("a" ^ "b") ^ "c");
    let powTok = repos.PostTermTree(&powTree);
    let powExpr = repos.At::<PowExpr>(powTok);
    jeeves_assert_eq!(ctx, powExpr.Poly().SizeChild(), 2);
    let leftPow = repos.At::<PowExpr>(powExpr.Poly().Child(0));
    jeeves_assert_eq!(ctx, leftPow.Poly().SizeChild(), 2);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, UnaryNotAndInequalityLexing, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Whitespace independence of !=
    let neTok1 = repos.ParseExpr("x!=y").unwrap();
    let neTok2 = repos.ParseExpr("x != y").unwrap();
    let expr1 = repos.At::<LogicExpr>(neTok1);
    let expr2 = repos.At::<LogicExpr>(neTok2);
    jeeves_assert_eq!(ctx, expr1.Op(), LogicOp::Ne);
    jeeves_assert_eq!(ctx, expr2.Op(), LogicOp::Ne);

    // 2. Unary prefix ! and not
    let notTok1 = repos.ParseExpr("!x").unwrap();
    let notTok2 = repos.ParseExpr("not x").unwrap();
    let n1 = repos.At::<LogicExpr>(notTok1);
    let n2 = repos.At::<LogicExpr>(notTok2);
    jeeves_assert_eq!(ctx, n1.Op(), LogicOp::Not);
    jeeves_assert_eq!(ctx, n2.Op(), LogicOp::Not);
    jeeves_assert!(ctx, n1.IsUnary());
    jeeves_assert!(ctx, n2.IsUnary());

    // 3. Compound negation: !(a > b)
    let compNotTok = repos.ParseExpr("!(a > b)").unwrap();
    let compNot = repos.At::<LogicExpr>(compNotTok);
    jeeves_assert_eq!(ctx, compNot.Op(), LogicOp::Not);
    let innerCmp = repos.At::<LogicExpr>(compNot.Left());
    jeeves_assert_eq!(ctx, innerCmp.Op(), LogicOp::Gt);

    // 4. Identifier special characters excluding !
    let specialTok = repos.ParseExpr("var.sub + ifn@1 + flag# - cost$").unwrap();
    jeeves_assert!(ctx, specialTok != u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TransactionalRollbackOnSyntaxErrors, |ctx| {
    let mut repos = ExprRepos::New();
    let _ = repos.ParseExpr("x + y").unwrap();
    let validExprs = repos.Size();
    let validVars = repos.SzVar();

    // Syntax errors must leave zero residue in repos
    jeeves_assert!(ctx, repos.ParseExpr("x + ").is_err());
    jeeves_assert_eq!(ctx, repos.Size(), validExprs);
    jeeves_assert_eq!(ctx, repos.SzVar(), validVars);

    jeeves_assert!(ctx, repos.ParseExpr("x y").is_err());
    jeeves_assert_eq!(ctx, repos.Size(), validExprs);
    jeeves_assert_eq!(ctx, repos.SzVar(), validVars);

    jeeves_assert!(ctx, repos.ParseExpr("if (a) then").is_err());
    jeeves_assert_eq!(ctx, repos.Size(), validExprs);
    jeeves_assert_eq!(ctx, repos.SzVar(), validVars);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, VarAttribSentinelAndLiteralNegation, |ctx| {
    let mut repos = ExprRepos::New();

    // Literal negation folding (1 node only, zero garbage nodes)
    let negTok = repos.ParseExpr("-42.5").unwrap();
    jeeves_assert_eq!(ctx, repos.Size(), 1);
    let real = repos.At::<RealExpr>(negTok);
    jeeves_assert_eq!(ctx, real.Value(), -42.5);

    // VarAttrib sentinel verification
    let attr = VarAttrib::New("testVar".to_string());
    jeeves_assert!(ctx, attr.IsIndependent());
    jeeves_assert!(ctx, !attr.IsDependent());
    jeeves_assert!(ctx, !attr.IsAggregate());
    jeeves_assert_eq!(ctx, attr.DepExpr(), u32::MAX);
    jeeves_assert_eq!(ctx, attr.AggrIndex(), u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, VarKindFlagsAndNonZeroConfiguration, |ctx| {
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".to_string(), true);
    let vIdx = repos.At::<VarExpr>(x).VarIndex();

    jeeves_assert!(ctx, !repos.VarAttrAt(vIdx).HasBits(VarKind::NonZero));
    jeeves_assert_eq!(ctx, repos.SetVarKind(vIdx, VarKind::NonZero, true), Ok(()));
    jeeves_assert!(ctx, repos.VarAttrAt(vIdx).HasBits(VarKind::NonZero));

    // Setting Prime bit preserves NonZero
    jeeves_assert_eq!(ctx, repos.SetVarKind(vIdx, VarKind::Prime, true), Ok(()));
    jeeves_assert!(ctx, repos.VarAttrAt(vIdx).HasBits(VarKind::NonZero));
    jeeves_assert!(ctx, repos.VarAttrAt(vIdx).HasBits(VarKind::Prime));

    // Toggle NonZero off preserves Prime
    jeeves_assert_eq!(ctx, repos.SetVarKind(vIdx, VarKind::NonZero, false), Ok(()));
    jeeves_assert!(ctx, !repos.VarAttrAt(vIdx).HasBits(VarKind::NonZero));
    jeeves_assert!(ctx, repos.VarAttrAt(vIdx).HasBits(VarKind::Prime));

    // Out of bounds variable ID returns Err
    jeeves_assert!(ctx,
                   repos.SetVarKind(999u32, VarKind::NonZero, true).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, StagingRollbackAndComposedGrammarMatch, |ctx| {
    let mut repos = ExprRepos::New();
    let _ = repos.VarCreate("a".to_string(), true);
    let initialExprCount = repos.Size();
    let initialVarCount = repos.SzVar();

    // Test composed grammar matching with ExprGrammar and ExprParseCtx
    let mut stream = FixedStream::from("123.45 trailing");
    let mut parser = Parser::New(&mut stream);
    let mut parseCtx = ExprParseCtx::New(&mut repos);
    jeeves_assert!(ctx,
                   parser.ParseGrammar(&ExprGrammar, &mut parseCtx, 0)
                         .is_some());
    jeeves_assert!(ctx, parseCtx.Publish().is_ok());
    jeeves_assert!(ctx, parseCtx.RootToken() != u32::MAX);
    jeeves_assert_eq!(ctx, repos.Size(), initialExprCount + 1);
    jeeves_assert_eq!(ctx, repos.SzVar(), initialVarCount);

    // Failed match discards temporary staging and leaves repos 100% untouched
    let mut badStream = FixedStream::from(") bad");
    let mut badParser = Parser::New(&mut badStream);
    let prevExprCount = repos.Size();
    let prevVarCount = repos.SzVar();
    let mut badCtx = ExprParseCtx::New(&mut repos);
    jeeves_assert!(ctx,
                   badParser.ParseGrammar(&ExprGrammar, &mut badCtx, 0)
                            .is_none());
    jeeves_assert_eq!(ctx, badCtx.RootToken(), u32::MAX);
    jeeves_assert_eq!(ctx, badCtx.StagedRoot(), u32::MAX);
    jeeves_assert_eq!(ctx, repos.Size(), prevExprCount);
    jeeves_assert_eq!(ctx, repos.SzVar(), prevVarCount);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, RecursionDepthLimitsAndCheckedConstructors, |ctx| {
    let mut repos = ExprRepos::New();

    // Pathological nested parentheses (300 deep) exceeds K_MAX_EXPR_DEPTH = 256
    let mut deep = String::new();
    USeg::FromLen(300).Traverse(|_| deep.push('('));
    deep.push_str("1.0");
    USeg::FromLen(300).Traverse(|_| deep.push(')'));
    jeeves_assert!(ctx, repos.ParseExpr(&deep).is_err());

    // Checked constructors validation
    let r1 = repos.RealCreate(10.0);
    let r2 = repos.RealCreate(20.0);

    // CheckedPowerCreate
    jeeves_assert!(ctx, repos.CheckedPowerCreate(r1, r2).is_ok());
    jeeves_assert!(ctx, repos.CheckedPowerCreate(r1, 9999u32).is_err());

    // CheckedLogicCreate: Not is invalid as binary
    jeeves_assert!(ctx, repos.CheckedLogicCreate(LogicOp::Not, r1, r2).is_err());
    jeeves_assert!(ctx, repos.CheckedLogicCreate(LogicOp::Eq, r1, r2).is_ok());
    jeeves_assert!(ctx,
                   repos.CheckedLogicCreate(LogicOp::Eq, r1, 9999u32).is_err());

    // CheckedLogicUnaryCreate: only Not is valid as unary
    jeeves_assert!(ctx, repos.CheckedLogicUnaryCreate(LogicOp::Eq, r1).is_err());
    jeeves_assert!(ctx, repos.CheckedLogicUnaryCreate(LogicOp::Not, r1).is_ok());
    jeeves_assert!(ctx,
                   repos.CheckedLogicUnaryCreate(LogicOp::Not, 9999u32)
                        .is_err());

    // CheckedCondCreate
    jeeves_assert!(ctx, repos.CheckedCondCreate(r1, r2, r1).is_ok());
    jeeves_assert!(ctx, repos.CheckedCondCreate(r1, 9999u32, r1).is_err());

    // CheckedFuncCreate
    jeeves_assert!(ctx, repos.CheckedFuncCreate("sin".to_string(), r1).is_ok());
    jeeves_assert!(ctx, repos.CheckedFuncCreate("".to_string(), r1).is_err());
    jeeves_assert!(ctx,
                   repos.CheckedFuncCreate("sin".to_string(), 9999u32).is_err());

    // TryAt safe access
    jeeves_assert!(ctx, repos.TryAt::<RealExpr>(r1).is_some());
    jeeves_assert!(ctx, repos.TryAt::<VarExpr>(r1).is_none());
    jeeves_assert!(ctx, repos.TryAt::<RealExpr>(9999u32).is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ReferenceEvaluatorBasicAndConditionals, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Basic arithmetic: 2 * x + 3
    let expr1 = repos.ParseExpr("2 * x + 3").unwrap();
    let named1 = [("x", 4.5)];
    let res1 = repos.EvaluateNamed(expr1, Arr::from(&named1)).unwrap();
    jeeves_assert_eq!(ctx, res1, 12.0);

    // 2. Multi-term sum & division: (a + b) / (c * d)
    let expr2 = repos.ParseExpr("(a + b) / (c * d)").unwrap();
    let named2 = [("a", 10.0), ("b", 20.0), ("c", 2.0), ("d", 3.0)];
    let res2 = repos.EvaluateNamed(expr2, Arr::from(&named2)).unwrap();
    jeeves_assert_eq!(ctx, res2, 5.0);

    // 3. Division by zero in denominator
    let namedZero = [("a", 10.0), ("b", 20.0), ("c", 0.0), ("d", 3.0)];
    let resZero = repos.EvaluateNamed(expr2, Arr::from(&namedZero));
    jeeves_assert_eq!(ctx, resZero, Err(EvalError::DivisionByZero));

    // 4. Strict laziness in conditionals: if (x == 0) 42 else (1 / x)
    let exprLazy = repos.ParseExpr("if (x == 0) 42 else (1 / x)").unwrap();
    let namedLazyZero = [("x", 0.0)];
    let resLazy = repos.EvaluateNamed(exprLazy, Arr::from(&namedLazyZero))
                       .unwrap();
    jeeves_assert_eq!(ctx, resLazy, 42.0);

    let namedLazyNonZero = [("x", 2.0)];
    let resLazy2 = repos.EvaluateNamed(exprLazy, Arr::from(&namedLazyNonZero))
                        .unwrap();
    jeeves_assert_eq!(ctx, resLazy2, 0.5);

    // 5. Short-circuit logic: (x != 0) and (1 / x > 0)
    let exprShortCircuit = repos.ParseExpr("(x != 0) and (1 / x > 0)").unwrap();
    let resShort = repos.EvaluateNamed(exprShortCircuit, Arr::from(&namedLazyZero))
                        .unwrap();
    jeeves_assert_eq!(ctx, resShort, 0.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco,
             ReferenceEvaluatorFunctionsAndDomainAssumptions,
             |ctx| {
                 let mut repos = ExprRepos::New();

                 // 1. Mathematical functions: sqrt, exp, log
                 let exprFunc = repos.ParseExpr("sqrt(a) + exp(b)").unwrap();
                 let namedFunc = [("a", 16.0), ("b", 0.0)];
                 let resFunc = repos.EvaluateNamed(exprFunc, Arr::from(&namedFunc))
                                    .unwrap();
                 jeeves_assert_eq!(ctx, resFunc, 5.0);

                 // Domain error on sqrt(-1)
                 let namedNegSqrt = [("a", -4.0), ("b", 0.0)];
                 let resNegSqrt = repos.EvaluateNamed(exprFunc, Arr::from(&namedNegSqrt));
                 jeeves_assert!(ctx, matches!(resNegSqrt, Err(EvalError::DomainError(_))));

                 // 2. NonZero variable assumption validation
                 let exprAssump = repos.ParseExpr("100 / y").unwrap();
                 let yId = repos.FindVar("y");
                 jeeves_assert!(ctx, yId != u32::MAX);
                 repos.SetVarKind(yId, VarKind::NonZero, true).unwrap();

                 // Bound to 0.0 violates NonZero assumption
                 let namedYZero = [("y", 0.0)];
                 let resYZero = repos.EvaluateNamed(exprAssump, Arr::from(&namedYZero));
                 jeeves_assert_eq!(ctx,
                                   resYZero,
                                   Err(EvalError::AssumptionViolated { var_id: yId,
                                                                       reason: "NonZero variable cannot be bound to zero", }));

                 // Bound to 5.0 succeeds
                 let namedYValid = [("y", 5.0)];
                 let resYValid = repos.EvaluateNamed(exprAssump, Arr::from(&namedYValid))
                                      .unwrap();
                 jeeves_assert_eq!(ctx, resYValid, 20.0);
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExprReposCheckpointRollbackTransaction, |ctx| {
    let mut repos = ExprRepos::New();
    let baseExpr = repos.ParseExpr("a + b").unwrap();
    jeeves_assert_eq!(ctx, repos.Size(), 3);
    jeeves_assert_eq!(ctx, repos.SzVar(), 2);

    let cp = repos.Checkpoint();

    // Perform speculative additions
    let _specExpr = repos.ParseExpr("c * d + e").unwrap();
    jeeves_assert!(ctx, repos.Size() > 3);
    jeeves_assert_eq!(ctx, repos.SzVar(), 5);

    // Rollback to checkpoint
    repos.Rollback(cp);
    jeeves_assert_eq!(ctx, repos.Size(), 3);
    jeeves_assert_eq!(ctx, repos.SzVar(), 2);
    jeeves_assert_eq!(ctx, repos.FindVar("c"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVar("d"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVar("e"), u32::MAX);

    // Original base expression remains completely valid and evaluatable
    let named = [("a", 10.0), ("b", 20.0)];
    let res = repos.EvaluateNamed(baseExpr, Arr::from(&named)).unwrap();
    jeeves_assert_eq!(ctx, res, 30.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco,
             OwningExpressionImportPreservesTargetOnFailure,
             |ctx| {
                 use crate::flux::IFluxImportSource;
                 use crate::fresco::ExprEntry;
                 use crate::shard::IGrammar;

                 let mut target = ExprEntry::Expr(Box::new(RealExpr::New(7.0)));
                 let original = format!("{}", &target as &dyn IFluxExportSource);
                 {
                     let mut descriptor = FieldImp::Null;
                     target.FetchFieldImp(&mut descriptor);
                     let FieldImp::Obj(mut importer) = descriptor else {
                         panic!("object expected");
                     };
                     importer.Field("Type")
                             .unwrap()
                             .TryPostStr("RealExpr")
                             .unwrap();
                     importer.Field("_Value").unwrap().TryPostF64(99.0).unwrap();
                 }
                 jeeves_assert_eq!(ctx,
                                   format!("{}", &target as &dyn IFluxExportSource),
                                   original);

                 let malformed = [r#"{"Type":"RealExpr","_Value":99} trailing"#,
                                  r#"{"Type":"RealExpr","_Value":99,"unknown":0}"#,
                                  r#"{"Type":"RealExpr","_Value":"wrong"}"#,
                                  r#"{"Type":"Unknown","_Value":99}"#,
                                  r#"{"Type":"SumExpr","_Poly":{"_CoSize":2,"_Children":[0]}}"#,
                                  r#"{"Type":"SumExpr","_Poly":{"_CoSize":0,"_Children":[0,1]}} trailing"#,
                                  r#"{"Type":"RealExpr","_Value":99"#];
                 USeg::FromLen(malformed.len() as u32).Traverse(|index| {
                     {
                         let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut target));
                         jeeves_assert!(ctx,
                                        JsonGrammar.ParseStr(malformed[index as usize], &mut json)
                                                   .is_err());
                     }
                     jeeves_assert_eq!(ctx,
                                       format!("{}", &target as &dyn IFluxExportSource),
                                       original);
                 });
                 {
                     let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut target));
                     jeeves_assert!(ctx,
                                    JsonGrammar.ParseStr(r#"{"Type":"RealExpr","_Value":99}"#,
                                                         &mut json)
                                               .is_ok());
                 }
                 let ExprEntry::Expr(expression) = &target else {
                     panic!("expression expected");
                 };
                 jeeves_assert_eq!(ctx,
                                   expression.Any().downcast_ref::<RealExpr>().unwrap().Value(),
                                   99.0);
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco,
             RepositoryImportStagesNestedChangesAndSymbolIndex,
             |ctx| {
                 use crate::shard::IGrammar;

                 let mut target = ExprRepos::New();
                 target.ParseExpr("x + 1").unwrap();
                 let original = format!("{}", &target as &dyn IFluxExportSource);
                 let malformed = [r#"{"_Exprs":[{"Type":"RealExpr","_Value":99}],"unknown":0}"#,
                                  r#"{"_VarAttribs":[{"_Name":"renamed"}],"_Exprs":[{"Type":"Unknown"}]}"#];
                 USeg::FromLen(malformed.len() as u32).Traverse(|index| {
                     {
                         let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut target));
                         jeeves_assert!(ctx,
                                        JsonGrammar.ParseStr(malformed[index as usize], &mut json)
                                                   .is_err());
                     }
                     jeeves_assert_eq!(ctx,
                                       format!("{}", &target as &dyn IFluxExportSource),
                                       original);
                 });
                 let mut replacement = ExprRepos::New();
                 replacement.ParseExpr("z + 2").unwrap();
                 let serialized = format!("{}", &replacement as &dyn IFluxExportSource);
                 let trailing = format!("{serialized} trailing");
                 {
                     let mut stream = FixedStream::from(trailing.as_str());
                     let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut target));
                     jeeves_assert!(ctx,
                                    matches!(JsonGrammar.ParseStream(&mut stream, &mut json),
                                             Err(crate::shard::ParseError::TrailingGarbage { .. })));
                 }
                 jeeves_assert_eq!(ctx,
                                   format!("{}", &target as &dyn IFluxExportSource),
                                   original);
                 {
                     let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut target));
                     jeeves_assert!(ctx, JsonGrammar.ParseStr(&serialized, &mut json).is_ok());
                 }
                 jeeves_assert!(ctx, target.FindVar("z") != u32::MAX);
                 jeeves_assert_eq!(ctx, target.FindVar("x"), u32::MAX);
                 jeeves_assert_eq!(ctx,
                                   format!("{}", &target as &dyn IFluxExportSource),
                                   serialized);
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ExprReposFluxRoundTripHeterogeneousAst, |ctx| {
    let mut repos = ExprRepos::New();
    let e1 = repos.ParseExpr("a + b * c").unwrap();
    let e2 = repos.ParseExpr("sin(x) ^ 2").unwrap();
    let e3 = repos.ParseExpr("if (a > b) (x + 1) else (y - 2)").unwrap();
    let e4 = repos.ParseExpr("not (a == b) and (c < d)").unwrap();

    let json_str = format!("{}", &repos as &dyn IFluxExportSource);
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"RealExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"VarExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"SumExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"ProdExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"PowExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"LogicExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"CondExpr\""));
    jeeves_assert!(ctx, json_str.contains("\"Type\": \"FuncExpr\""));

    // Deserialize into fresh repos
    let mut restored = ExprRepos::New();
    {
        let mut stream = FixedStream::from(json_str.as_str());
        let mut parser = Parser::New(&mut stream);
        let mut json = JsonParseCtx::New(FieldImp::FluxSource(&mut restored));
        let matched = parser.ParseGrammar(&JsonGrammar, &mut json, 0);
        jeeves_assert!(ctx, matched.is_some());
    }

    // Verify restored state
    jeeves_assert_eq!(ctx, restored.Size(), repos.Size());
    jeeves_assert_eq!(ctx, restored.SzVar(), repos.SzVar());

    // Verify evaluation on restored expressions
    let bindings = [("a", 5.0),
                    ("b", 3.0),
                    ("c", 2.0),
                    ("d", 10.0),
                    ("x", 0.5),
                    ("y", 8.0)];
    let bind_arr = Arr::from(&bindings);

    let res_orig1 = repos.EvaluateNamed(e1, bind_arr).unwrap();
    let res_rest1 = restored.EvaluateNamed(e1, bind_arr).unwrap();
    jeeves_assert_eq!(ctx, res_rest1, res_orig1);

    let res_orig2 = repos.EvaluateNamed(e2, bind_arr).unwrap();
    let res_rest2 = restored.EvaluateNamed(e2, bind_arr).unwrap();
    jeeves_assert_eq!(ctx, res_rest2, res_orig2);

    let res_orig3 = repos.EvaluateNamed(e3, bind_arr).unwrap();
    let res_rest3 = restored.EvaluateNamed(e3, bind_arr).unwrap();
    jeeves_assert_eq!(ctx, res_rest3, res_orig3);

    let res_orig4 = repos.EvaluateNamed(e4, bind_arr).unwrap();
    let res_rest4 = restored.EvaluateNamed(e4, bind_arr).unwrap();
    jeeves_assert_eq!(ctx, res_rest4, res_orig4);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco,
             SymbolicDifferentiationAndPolynomialNormalization,
             |ctx| {
                 use crate::fresco::{CanonicalPolynomial, Differentiate, ExprRepos};
                 use crate::silo::Arr;

                 let mut repos = ExprRepos::New();
                 let x = repos.VarCreate("x".to_string(), true);
                 let xVarId = repos.FindVar("x");

                 // 1. Differentiate f(x) = 3*x^2 + 5*x - 7
                 // f'(x) = 6*x + 5
                 let c3 = repos.RealCreate(3.0);
                 let c2 = repos.RealCreate(2.0);
                 let c5 = repos.RealCreate(5.0);
                 let c7 = repos.RealCreate(7.0);

                 let xSquared = repos.PowerCreate(x, c2);
                 let term1 = repos.MultCreate(c3, xSquared);
                 let term2 = repos.MultCreate(c5, x);
                 let sum1 = repos.AddCreate(term1, term2);
                 let fx = repos.DiffCreate(sum1, c7);

                 let dfx = Differentiate(&mut repos, fx, xVarId).unwrap();

                 let bindVal = [("x", 4.0)];
                 let bindArr = Arr::from(&bindVal);

                 // f'(4) = 6*4 + 5 = 29
                 let dfVal = repos.EvaluateNamed(dfx, bindArr).unwrap();
                 jeeves_assert!(ctx, (dfVal - 29.0).abs() < 1e-6);

                 // 2. Trigonometric differentiation: g(x) = sin(x) -> g'(x) = cos(x)
                 let sinX = repos.FuncCreate("sin".to_string(), x);
                 let dSinX = Differentiate(&mut repos, sinX, xVarId).unwrap();
                 let bindZero = [("x", 0.0)];
                 let cosZeroVal = repos.EvaluateNamed(dSinX, Arr::from(&bindZero)).unwrap();
                 jeeves_assert!(ctx, (cosZeroVal - 1.0).abs() < 1e-6);

                 // 3. Polynomial Normalization: (x + 2) * (x - 3) = x^2 - x - 6
                 let cTwo = repos.RealCreate(2.0);
                 let cThree = repos.RealCreate(3.0);
                 let factor1 = repos.AddCreate(x, cTwo);
                 let factor2 = repos.DiffCreate(x, cThree);
                 let polyExpr = repos.MultCreate(factor1, factor2);

                 let canon = CanonicalPolynomial::FromExpr(&repos, polyExpr).unwrap();
                 jeeves_assert_eq!(ctx, canon.Degree(), 2);
                 jeeves_assert_eq!(ctx, canon.TermCount(), 3);

                 // Reconstruct canonical polynomial in ExprRepos
                 let canonExpr = canon.ToExpr(&mut repos);

                 // Evaluate both at x = 5: (5+2)*(5-3) = 14, 5^2 - 5 - 6 = 14
                 let bindFive = [("x", 5.0)];
                 let bindFiveArr = Arr::from(&bindFive);
                 let origRes = repos.EvaluateNamed(polyExpr, bindFiveArr).unwrap();
                 let canonRes = repos.EvaluateNamed(canonExpr, bindFiveArr).unwrap();
                 jeeves_assert_eq!(ctx, origRes, 14.0);
                 jeeves_assert_eq!(ctx, canonRes, 14.0);
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorShapeOperationsAndBroadcasting, |ctx| {
    let vShape = TensorShape::Vector(4).unwrap();
    jeeves_assert_eq!(ctx, vShape.Rank(), 1);
    jeeves_assert_eq!(ctx, vShape.TotalElements(), 4);
    jeeves_assert_eq!(ctx, vShape.SubShape().unwrap(), TensorShape::Scalar());

    let mShape = TensorShape::Matrix(3, 4).unwrap();
    jeeves_assert_eq!(ctx, mShape.Rank(), 2);
    jeeves_assert_eq!(ctx, mShape.TotalElements(), 12);
    jeeves_assert_eq!(ctx,
                      mShape.SubShape().unwrap(),
                      TensorShape::Vector(4).unwrap());
    jeeves_assert_eq!(ctx,
                      mShape.SliceShape(1).unwrap(),
                      TensorShape::Vector(4).unwrap());
    jeeves_assert_eq!(ctx, mShape.SliceShape(2).unwrap(), TensorShape::Scalar());
    jeeves_assert_eq!(ctx, mShape.LeadingOffset(Arr::from(&[1])).unwrap(), 4);
    jeeves_assert_eq!(ctx, mShape.LeadingOffset(Arr::from(&[2, 3])).unwrap(), 11);

    let t3 = TensorShape::FromSlice(&[2, 3, 4]).unwrap();
    jeeves_assert_eq!(ctx, t3.Rank(), 3);
    jeeves_assert_eq!(ctx, t3.TotalElements(), 24);
    jeeves_assert_eq!(ctx,
                      t3.SubShape().unwrap(),
                      TensorShape::Matrix(3, 4).unwrap());
    jeeves_assert_eq!(ctx,
                      t3.SliceShape(2).unwrap(),
                      TensorShape::Vector(4).unwrap());

    let bA = TensorShape::Matrix(3, 1).unwrap();
    let bB = TensorShape::Matrix(1, 4).unwrap();
    let bOut = bA.BroadcastWith(&bB).unwrap();
    jeeves_assert_eq!(ctx, bOut, TensorShape::Matrix(3, 4).unwrap());

    let bVec = TensorShape::Vector(4).unwrap();
    let b3Out = t3.BroadcastWith(&bVec).unwrap();
    jeeves_assert_eq!(ctx, b3Out, t3);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorVariablesAndSubVarHierarchy, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Vector Variable
    let vId = repos.VectorVarCreate("v", 3).unwrap();
    jeeves_assert!(ctx, repos.VarAttrAt(vId).Shape().IsVector());
    let v0 = repos.SubVar(vId, Arr::from(&[0])).unwrap();
    let v1 = repos.SubVar(vId, Arr::from(&[1])).unwrap();
    let v2 = repos.SubVar(vId, Arr::from(&[2])).unwrap();
    jeeves_assert_eq!(ctx, repos.VarNameAt(v1), "v[1]");
    jeeves_assert_eq!(ctx, repos.FindVar("v[1]"), v1);
    jeeves_assert!(ctx, repos.VarAttrAt(v0).IsLeafSubVar());
    jeeves_assert!(ctx, repos.VarAttrAt(v2).IsLeafSubVar());

    // 2. Matrix Variable: SubVar of lower shape (row of matrix)
    let mId = repos.MatrixVarCreate("M", 2, 3).unwrap();
    jeeves_assert!(ctx, repos.VarAttrAt(mId).Shape().IsMatrix());

    let row0 = repos.SubVar(mId, Arr::from(&[0])).unwrap();
    let row1 = repos.SubVar(mId, Arr::from(&[1])).unwrap();
    jeeves_assert_eq!(ctx,
                      *repos.VarAttrAt(row0).Shape(),
                      TensorShape::Vector(3).unwrap());
    jeeves_assert_eq!(ctx,
                      *repos.VarAttrAt(row1).Shape(),
                      TensorShape::Vector(3).unwrap());
    jeeves_assert!(ctx, repos.VarAttrAt(row0).IsSubTensor());
    jeeves_assert_eq!(ctx, repos.VarNameAt(row0), "M[0]");
    jeeves_assert_eq!(ctx, repos.FindVar("M[0]"), row0);
    jeeves_assert_eq!(ctx, repos.FindVar("M[1]"), row1);

    // Leaf element via matrix index and via row index
    let elem02FromMatrix = repos.SubVar(mId, Arr::from(&[0, 2])).unwrap();
    let elem02FromRow = repos.SubVar(row0, Arr::from(&[2])).unwrap();
    jeeves_assert_eq!(ctx, elem02FromMatrix, elem02FromRow);
    jeeves_assert_eq!(ctx, repos.FindVar("M[0,2]"), elem02FromMatrix);
    jeeves_assert_eq!(ctx, repos.FindVar("M[0][2]"), elem02FromMatrix);

    // 3. 3D Tensor Variable: SubVar of lower shape (matrix slice)
    let tShape = TensorShape::FromSlice(&[2, 3, 4]).unwrap();
    let tId = repos.TensorVarCreate("T", tShape).unwrap();
    let slice0 = repos.SubVar(tId, Arr::from(&[0])).unwrap();
    jeeves_assert_eq!(ctx,
                      *repos.VarAttrAt(slice0).Shape(),
                      TensorShape::Matrix(3, 4).unwrap());
    let elem123 = repos.SubVar(tId, Arr::from(&[1, 2, 3])).unwrap();
    jeeves_assert!(ctx, repos.VarAttrAt(elem123).IsLeafSubVar());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorExprAlgebraAndContractions, |ctx| {
    let mut repos = ExprRepos::New();

    // Matrix M (2x3) and Vector v (3)
    let mVals = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let m = TensorExpr::FromReals(&mut repos,
                                  TensorShape::Matrix(2, 3).unwrap(),
                                  Arr::from(&mVals)).unwrap();
    let vVals = [10.0, 20.0, 30.0];
    let v = TensorExpr::FromReals(&mut repos,
                                  TensorShape::Vector(3).unwrap(),
                                  Arr::from(&vVals)).unwrap();

    // Row extraction yields lower shape (vector)
    let r0 = m.Row(0).unwrap();
    jeeves_assert_eq!(ctx, *r0.Shape(), TensorShape::Vector(3).unwrap());
    let r1 = m.SubTensor(1).unwrap();
    jeeves_assert_eq!(ctx, *r1.Shape(), TensorShape::Vector(3).unwrap());

    // Column extraction yields vector
    let c1 = m.Col(1).unwrap();
    jeeves_assert_eq!(ctx, *c1.Shape(), TensorShape::Vector(2).unwrap());

    // Dot product: r0 . v = 1*10 + 2*20 + 3*30 = 140
    let dotExpr = TensorExpr::VectorDot(&mut repos, &r0, &v).unwrap();
    let dotVal = repos.Evaluate(dotExpr, Arr::Empty()).unwrap();
    jeeves_assert_eq!(ctx, dotVal, 140.0);

    // Matrix-vector multiply: M v = [140, 320]
    let mv = TensorExpr::MatVecMul(&mut repos, &m, &v).unwrap();
    let mvVals = repos.EvaluateTensor(&mv, Arr::Empty()).unwrap();
    jeeves_assert_eq!(ctx, mvVals[0], 140.0);
    jeeves_assert_eq!(ctx, mvVals[1], 320.0);

    // Matrix-matrix multiply: A (2x2) * B (2x2)
    let a = TensorExpr::FromReals(&mut repos,
                                  TensorShape::Matrix(2, 2).unwrap(),
                                  Arr::from(&[1.0, 2.0, 3.0, 4.0])).unwrap();
    let b = TensorExpr::FromReals(&mut repos,
                                  TensorShape::Matrix(2, 2).unwrap(),
                                  Arr::from(&[5.0, 6.0, 7.0, 8.0])).unwrap();
    let ab = TensorExpr::MatMul(&mut repos, &a, &b).unwrap();
    let abVals = repos.EvaluateTensor(&ab, Arr::Empty()).unwrap();
    jeeves_assert_eq!(ctx, abVals[0], 19.0);
    jeeves_assert_eq!(ctx, abVals[1], 22.0);
    jeeves_assert_eq!(ctx, abVals[2], 43.0);
    jeeves_assert_eq!(ctx, abVals[3], 50.0);

    // Transpose
    let aT = a.Transpose().unwrap();
    let aTVals = repos.EvaluateTensor(&aT, Arr::Empty()).unwrap();
    jeeves_assert_eq!(ctx, aTVals[0], 1.0);
    jeeves_assert_eq!(ctx, aTVals[1], 3.0);
    jeeves_assert_eq!(ctx, aTVals[2], 2.0);
    jeeves_assert_eq!(ctx, aTVals[3], 4.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorVectorCalculusAndJacobian, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Vector Variable Gradient: f(x) = x0^2 + 2*x1^2 + 3*x2^2
    let xVecId = repos.VectorVarCreate("x", 3).unwrap();
    let x0 = repos.SubVarLinearExpr(xVecId, 0).unwrap();
    let x1 = repos.SubVarLinearExpr(xVecId, 1).unwrap();
    let x2 = repos.SubVarLinearExpr(xVecId, 2).unwrap();

    let c2 = repos.RealCreate(2.0);
    let c3 = repos.RealCreate(3.0);
    let x0Sq = repos.PowerCreate(x0, c2);
    let x1Sq = repos.PowerCreate(x1, c2);
    let x2Sq = repos.PowerCreate(x2, c2);
    let t1 = repos.MultCreate(c2, x1Sq);
    let t2 = repos.MultCreate(c3, x2Sq);
    let sum1 = repos.AddCreate(x0Sq, t1);
    let f = repos.AddCreate(sum1, t2);

    let grad = DifferentiateVector(&mut repos, f, xVecId).unwrap();
    jeeves_assert_eq!(ctx, *grad.Shape(), TensorShape::Vector(3).unwrap());

    let binds = [("x[0]", 1.0), ("x[1]", 2.0), ("x[2]", 3.0)];
    let gradVals = repos.EvaluateTensorNamed(&grad, Arr::from(&binds)).unwrap();
    jeeves_assert!(ctx, (gradVals[0] - 2.0).abs() < 1e-6);
    jeeves_assert!(ctx, (gradVals[1] - 8.0).abs() < 1e-6);
    jeeves_assert!(ctx, (gradVals[2] - 18.0).abs() < 1e-6);

    // 2. Differentiating with respect to a Row SubVar of a Matrix!
    let mId = repos.MatrixVarCreate("M", 2, 2).unwrap();
    let row0Id = repos.SubVar(mId, Arr::from(&[0])).unwrap();
    let m00 = repos.SubVarExpr(mId, Arr::from(&[0, 0])).unwrap();
    let m01 = repos.SubVarExpr(mId, Arr::from(&[0, 1])).unwrap();
    let m00Sq = repos.PowerCreate(m00, c2);
    let m01Term = repos.MultCreate(c3, m01);
    let g = repos.AddCreate(m00Sq, m01Term);
    let rowGrad = DifferentiateVector(&mut repos, g, row0Id).unwrap();
    jeeves_assert_eq!(ctx, *rowGrad.Shape(), TensorShape::Vector(2).unwrap());

    // 3. Jacobian Matrix: r = [s0*s1 - 2, s0^2 + s1^2 - 5]
    let sId = repos.VectorVarCreate("s", 2).unwrap();
    let s0 = repos.SubVarLinearExpr(sId, 0).unwrap();
    let s1 = repos.SubVarLinearExpr(sId, 1).unwrap();
    let sProd = repos.MultCreate(s0, s1);
    let r0 = repos.DiffCreate(sProd, c2);
    let c5 = repos.RealCreate(5.0);
    let s0Sq = repos.PowerCreate(s0, c2);
    let s1Sq = repos.PowerCreate(s1, c2);
    let sSum = repos.AddCreate(s0Sq, s1Sq);
    let r1 = repos.DiffCreate(sSum, c5);

    let rElems = crate::silo::Buff::FromArr(Arr::from(&[r0, r1]));
    let resVec = TensorExpr::New(TensorShape::Vector(2).unwrap(), rElems).unwrap();
    let jac = Jacobian(&mut repos, &resVec, sId).unwrap();
    jeeves_assert_eq!(ctx, *jac.Shape(), TensorShape::Matrix(2, 2).unwrap());

    let sBinds = [("s[0]", 1.0), ("s[1]", 2.0)];
    let jacVals = repos.EvaluateTensorNamed(&jac, Arr::from(&sBinds)).unwrap();
    jeeves_assert!(ctx, (jacVals[0] - 2.0).abs() < 1e-6);
    jeeves_assert!(ctx, (jacVals[1] - 1.0).abs() < 1e-6);
    jeeves_assert!(ctx, (jacVals[2] - 2.0).abs() < 1e-6);
    jeeves_assert!(ctx, (jacVals[3] - 4.0).abs() < 1e-6);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorMultiLevelSubVarIndexing, |ctx| {
    let mut repos = ExprRepos::New();

    // Shape (2, 3, 4)
    let tShape = TensorShape::FromSlice(&[2, 3, 4]).unwrap();
    let tId = repos.TensorVarCreate("T", tShape).unwrap();

    // SubVar at index &[1] should be a Matrix(3, 4)
    let slice1 = repos.SubVar(tId, Arr::from(&[1])).unwrap();
    jeeves_assert_eq!(ctx,
                      *repos.VarAttrAt(slice1).Shape(),
                      TensorShape::Matrix(3, 4).unwrap());
    jeeves_assert_eq!(ctx, repos.VarNameAt(slice1), "T[1]");

    // SubVar at index &[1, 2] should be a Vector(4) - P1 verification!
    let row12 = repos.SubVar(tId, Arr::from(&[1, 2])).unwrap();
    jeeves_assert_eq!(ctx,
                      *repos.VarAttrAt(row12).Shape(),
                      TensorShape::Vector(4).unwrap());
    jeeves_assert_eq!(ctx, repos.VarNameAt(row12), "T[1,2]");
    jeeves_assert!(ctx, repos.VarAttrAt(row12).IsSubTensor());

    // SubVar at index &[1, 2, 3] should be a Leaf scalar
    let leaf123 = repos.SubVar(tId, Arr::from(&[1, 2, 3])).unwrap();
    jeeves_assert!(ctx, repos.VarAttrAt(leaf123).Shape().IsScalar());
    jeeves_assert!(ctx, repos.VarAttrAt(leaf123).IsLeafSubVar());
    jeeves_assert_eq!(ctx, repos.VarNameAt(leaf123), "T[1,2,3]");

    // Traversal through intermediate node should yield the same leaf
    let leafViaRow = repos.SubVar(row12, Arr::from(&[3])).unwrap();
    jeeves_assert_eq!(ctx, leafViaRow, leaf123);

    // Linear indexing from sub-tensor: row12 has 4 elements, offset corresponds to 1*12 + 2*4 = 20
    let leaf0ViaRow = repos.SubVarLinear(row12, 0).unwrap();
    let leaf3ViaRow = repos.SubVarLinear(row12, 3).unwrap();
    jeeves_assert_eq!(ctx, leaf3ViaRow, leaf123);
    jeeves_assert_eq!(ctx, repos.VarAttrAt(leaf0ViaRow).SubVarOffset(), 20);

    // Linear indexing on a root scalar variable returns the scalar itself
    let scalarId = repos.ScalarVarCreate("scalarRoot").unwrap();
    jeeves_assert_eq!(ctx, repos.SubVarLinear(scalarId, 0).unwrap(), scalarId);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorShapeValidationAndOverflow, |ctx| {
    // 1. Overflow element count
    let overRes = TensorShape::FromSlice(&[2, 65536, 65536]);
    jeeves_assert!(ctx, matches!(overRes, Err(ShapeError::Overflow)));

    // 2. Zero dimensions in Vector and Matrix
    let vZero = TensorShape::Vector(0);
    jeeves_assert!(ctx, matches!(vZero, Err(ShapeError::ZeroDimension(0))));

    let mZero = TensorShape::Matrix(0, 5);
    jeeves_assert!(ctx, matches!(mZero, Err(ShapeError::ZeroDimension(0))));

    let mZeroCol = TensorShape::Matrix(5, 0);
    jeeves_assert!(ctx, matches!(mZeroCol, Err(ShapeError::ZeroDimension(1))));

    // 3. Zero dimensions in FromSlice
    let sZero = TensorShape::FromSlice(&[0]);
    jeeves_assert!(ctx, matches!(sZero, Err(ShapeError::ZeroDimension(0))));

    let sZeroMulti = TensorShape::FromSlice(&[2, 0, 4]);
    jeeves_assert!(ctx, matches!(sZeroMulti, Err(ShapeError::ZeroDimension(1))));

    // 4. Valid constructors succeed
    let vOk = TensorShape::Vector(5).unwrap();
    jeeves_assert_eq!(ctx, vOk.TotalElements(), 5);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorSymbolCollisionAndExactNameLookup, |ctx| {
    let mut repos = ExprRepos::New();

    // 1. Create vector "x"
    let xId = repos.VectorVarCreate("x", 3).unwrap();
    jeeves_assert_eq!(ctx, repos.FindVar("x"), xId);

    // Repeated creation of "x" must fail
    let dupX = repos.VectorVarCreate("x", 3);
    jeeves_assert!(ctx, matches!(dupX, Err(ShapeError::DuplicateSymbol(_))));

    // Creation of scalar "x" must fail
    let dupScalarX = repos.ScalarVarCreate("x");
    jeeves_assert!(ctx,
                   matches!(dupScalarX, Err(ShapeError::DuplicateSymbol(_))));

    // Creation of another aggregate whose child collides must fail
    let childCollision = repos.ScalarVarCreate("x[1]");
    jeeves_assert!(ctx,
                   matches!(childCollision, Err(ShapeError::DuplicateSymbol(_))));

    // 2. Exact name lookup with brackets: registered scalar named "A[0][1]"
    let exactId = repos.ScalarVarCreate("A[0][1]").unwrap();
    jeeves_assert_eq!(ctx, repos.FindVar("A[0][1]"), exactId);
    jeeves_assert_eq!(ctx, repos.FindVarExact("A[0][1]"), exactId);

    // Normalization doesn't break finding exact match first
    let otherId = repos.ScalarVarCreate("B[0,1]").unwrap();
    jeeves_assert_eq!(ctx, repos.FindVar("B[0][1]"), otherId);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, JacobianPrevalidationAndRollback, |ctx| {
    let mut repos = ExprRepos::New();

    let xId = repos.VectorVarCreate("x", 2).unwrap();
    let x0 = repos.SubVarLinearExpr(xId, 0).unwrap();
    let c1 = repos.RealCreate(1.0);
    let validRoot = repos.AddCreate(x0, c1);
    let invalidRoot = 999999u32; // non-existent node

    let initialSize = repos.Size();

    // Residual vector containing a valid root followed by an invalid ID
    let rElems = crate::silo::Buff::FromArr(Arr::from(&[validRoot, invalidRoot]));
    let resVec = TensorExpr::New(TensorShape::Vector(2).unwrap(), rElems).unwrap();

    // Calling Jacobian must fail
    let jacRes = Jacobian(&mut repos, &resVec, xId);
    jeeves_assert!(ctx, jacRes.is_err());

    // Repository size must be rolled back and exactly match initialSize
    jeeves_assert_eq!(ctx, repos.Size(), initialSize);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, TensorNumericalBroadcasting, |ctx| {
    let mut repos = ExprRepos::New();

    // Broadcast matrix (3, 1) and matrix (1, 4) -> (3, 4)
    let colVals = [1.0, 2.0, 3.0];
    let rowVals = [10.0, 20.0, 30.0, 40.0];

    let colShape = TensorShape::Matrix(3, 1).unwrap();
    let rowShape = TensorShape::Matrix(1, 4).unwrap();
    let colExpr = TensorExpr::FromReals(&mut repos, colShape, Arr::from(&colVals)).unwrap();
    let rowExpr = TensorExpr::FromReals(&mut repos, rowShape, Arr::from(&rowVals)).unwrap();

    let sumExpr = TensorExpr::TensorAdd(&mut repos, &colExpr, &rowExpr).unwrap();
    jeeves_assert_eq!(ctx, *sumExpr.Shape(), TensorShape::Matrix(3, 4).unwrap());

    let evalVals = repos.EvaluateTensor(&sumExpr, Arr::Empty()).unwrap();
    jeeves_assert_eq!(ctx, evalVals.Len(), 12);

    // Row 0: 1+10, 1+20, 1+30, 1+40 -> 11, 21, 31, 41
    jeeves_assert_eq!(ctx, evalVals[0], 11.0);
    jeeves_assert_eq!(ctx, evalVals[1], 21.0);
    jeeves_assert_eq!(ctx, evalVals[2], 31.0);
    jeeves_assert_eq!(ctx, evalVals[3], 41.0);

    // Row 1: 2+10, 2+20, 2+30, 2+40 -> 12, 22, 32, 42
    jeeves_assert_eq!(ctx, evalVals[4], 12.0);
    jeeves_assert_eq!(ctx, evalVals[5], 22.0);
    jeeves_assert_eq!(ctx, evalVals[6], 32.0);
    jeeves_assert_eq!(ctx, evalVals[7], 42.0);

    // Row 2: 3+10, 3+20, 3+30, 3+40 -> 13, 23, 33, 43
    jeeves_assert_eq!(ctx, evalVals[8], 13.0);
    jeeves_assert_eq!(ctx, evalVals[9], 23.0);
    jeeves_assert_eq!(ctx, evalVals[10], 33.0);
    jeeves_assert_eq!(ctx, evalVals[11], 43.0);
});

jeeves_test!(Fresco, ScalarCalculusAndMatrixEvaluation, |ctx| {
    use crate::fresco::Differentiate;

    let mut repos = ExprRepos::New();

    // A. Scalar Function: f(x) = x^2 - 4
    let x_expr = repos.VarCreate("x".to_string(), true);
    let x_var = repos.At::<VarExpr>(x_expr).VarIndex();

    let x_squared = repos.MultCreate(x_expr, x_expr);
    let four = repos.RealCreate(4.0);
    let fx = repos.DiffCreate(x_squared, four);

    // Symbolic derivative: f'(x) = 2*x
    let dfx = Differentiate(&mut repos, fx, x_var).expect("Symbolic derivative of x^2 - 4");

    // Evaluations at x = 3.0: f(3.0) = 5.0, f'(3.0) = 6.0
    let bindings = [("x", 3.0)];
    let val_f = repos.EvaluateNamed(fx, Arr::from(&bindings))
                     .expect("Evaluation of f(3.0)");
    jeeves_assert_eq!(ctx, val_f, 5.0);

    let val_df = repos.EvaluateNamed(dfx, Arr::from(&bindings))
                      .expect("Evaluation of f'(3.0)");
    jeeves_assert_eq!(ctx, val_df, 6.0);

    // B. Matrix: M = [[x, 1.0], [0.0, 2.0]]
    let one = repos.RealCreate(1.0);
    let zero = repos.RealCreate(0.0);
    let two = repos.RealCreate(2.0);
    let m_shape = TensorShape::Matrix(2, 2).expect("2x2 shape");
    let mut elem_stash = crate::silo::Stash::New();
    elem_stash.Push(x_expr);
    elem_stash.Push(one);
    elem_stash.Push(zero);
    elem_stash.Push(two);
    let matrix_expr =
        TensorExpr::FromElements(m_shape, elem_stash.IntoBuff()).expect("matrix expr");

    let eval_m = repos.EvaluateTensorNamed(&matrix_expr, Arr::from(&bindings))
                      .expect("Matrix evaluation");
    jeeves_assert_eq!(ctx, eval_m[0], 3.0);
    jeeves_assert_eq!(ctx, eval_m[1], 1.0);
    jeeves_assert_eq!(ctx, eval_m[2], 0.0);
    jeeves_assert_eq!(ctx, eval_m[3], 2.0);
});

//-------------------------------------------------------------------------------------------------

// 3. Work budgets, cancellation, lazy branch evaluation, and atomicity
jeeves_test!(Fresco, EvaluatorWorkBudgetsAndCancellation, |ctx| {
    use crate::fresco::{EvalError, EvalLimits, ExprRepos, LogicOp, TensorExpr, TensorShape};
    use crate::silo::Arr;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    let mut repo = ExprRepos::New();
    let x = repo.VarCreate("x".to_string(), true);
    let y = repo.VarCreate("y".to_string(), true);
    let two = repo.RealCreate(2.0);
    let zero = repo.RealCreate(0.0);
    let one = repo.RealCreate(1.0);

    // Initial repo size
    let _initialRepoSize = repo.Size();

    // A. Recursion depth limit
    let mut deepChain = x;
    let mut i = 0u32;
    while i < 15 {
        deepChain = repo.AddCreate(deepChain, one);
        i += 1;
    }
    let bindings = [5.0f64, 10.0f64];
    let bindArr = Arr::from(&bindings);

    let depthLimits = EvalLimits { _MaxDepth: 5,
                                   ..EvalLimits::default() };
    let depthErr = repo.EvaluateWithLimits(deepChain, bindArr, &depthLimits);
    jeeves_assert_eq!(ctx, depthErr, Err(EvalError::RecursionLimitExceeded));

    // B. Node budget exceeded
    let nodeLimits = EvalLimits { _MaxNodes: 4,
                                  ..EvalLimits::default() };
    let nodeErr = repo.EvaluateWithLimits(deepChain, bindArr, &nodeLimits);
    jeeves_assert!(ctx,
                   matches!(nodeErr, Err(EvalError::NodeBudgetExceeded { limit: 4, .. })));

    // C. Edge budget exceeded
    let edgeLimits = EvalLimits { _MaxEdges: 3,
                                  ..EvalLimits::default() };
    let edgeErr = repo.EvaluateWithLimits(deepChain, bindArr, &edgeLimits);
    jeeves_assert!(ctx,
                   matches!(edgeErr, Err(EvalError::EdgeBudgetExceeded { limit: 3, .. })));

    // D. Shared visit limit in DAG
    let x0 = repo.AddCreate(x, y);
    let x1 = repo.MultCreate(x0, x0);
    let x2 = repo.AddCreate(x1, x1);
    let x3 = repo.MultCreate(x2, x2);

    let sharedLimits = EvalLimits { _MaxSharedVisits: 2,
                                    ..EvalLimits::default() };
    let sharedErr = repo.EvaluateWithLimits(x3, bindArr, &sharedLimits);
    jeeves_assert!(ctx,
                   matches!(sharedErr,
                            Err(EvalError::SharedVisitBudgetExceeded { limit: 2, .. })));

    // E. Result budget exceeded in Tensor evaluation
    let vecShape = TensorShape::Vector(4).unwrap();
    let tensorExpr =
        TensorExpr::FromRealsSlice(&mut repo, vecShape, &[1.0, 2.0, 3.0, 4.0]).unwrap();
    let resultLimits = EvalLimits { _MaxResults: 2,
                                    ..EvalLimits::default() };
    let resultErr = repo.EvaluateTensorWithLimits(&tensorExpr, Arr::Empty(), &resultLimits);
    jeeves_assert!(ctx,
                   matches!(resultErr,
                            Err(EvalError::ResultBudgetExceeded { limit:    2,
                                                                  computed: 3, })));

    // F. Cooperative cancellation
    let cancelFlag = AtomicBool::new(true);
    let cancelLimits = EvalLimits { _CancelFlag: Some(&cancelFlag),
                                    ..EvalLimits::default() };
    let cancelErr = repo.EvaluateWithLimits(x0, bindArr, &cancelLimits);
    jeeves_assert_eq!(ctx, cancelErr, Err(EvalError::Cancelled));

    // G. Cooperative deadline expiration
    let deadlineLimits =
        EvalLimits { _Deadline: Some(Instant::now().checked_sub(Duration::from_millis(50))
                                                   .unwrap()),
                     ..EvalLimits::default() };
    let deadlineErr = repo.EvaluateWithLimits(x0, bindArr, &deadlineLimits);
    jeeves_assert_eq!(ctx, deadlineErr, Err(EvalError::DeadlineExceeded));

    // H. Inactive invalid branches remain unevaluated (lazy evaluation)
    // 1. Cond with division by zero in inactive false branch
    let divByZero = repo.DivCreate(one, zero);
    let condTrue = repo.CondCreate(one, two, divByZero);
    let condOutcome = repo.EvaluateWithLimits(condTrue, bindArr, &EvalLimits::default())
                          .unwrap();
    jeeves_assert_eq!(ctx, condOutcome._Value, 2.0);

    // 2. Cond with invalid node ID in inactive true branch
    let condFalse = repo.CondCreate(zero, 999999u32, two);
    let condFalseOutcome = repo.EvaluateWithLimits(condFalse, bindArr, &EvalLimits::default())
                               .unwrap();
    jeeves_assert_eq!(ctx, condFalseOutcome._Value, 2.0);

    // 3. Logic And short-circuit
    let andShort = repo.LogicCreate(LogicOp::And, zero, divByZero);
    let andOutcome = repo.EvaluateWithLimits(andShort, bindArr, &EvalLimits::default())
                         .unwrap();
    jeeves_assert_eq!(ctx, andOutcome._Value, 0.0);

    // 4. Logic Or short-circuit
    let orShort = repo.LogicCreate(LogicOp::Or, one, divByZero);
    let orOutcome = repo.EvaluateWithLimits(orShort, bindArr, &EvalLimits::default())
                        .unwrap();
    jeeves_assert_eq!(ctx, orOutcome._Value, 1.0);

    // I. Atomicity: Evaluation failures never grow or corrupt the repository
    let postFailRepoSize = repo.Size();
    let normalOutcome = repo.EvaluateWithLimits(x0, bindArr, &EvalLimits::default())
                            .unwrap();
    jeeves_assert_eq!(ctx, normalOutcome._Value, 15.0);
    jeeves_assert_eq!(ctx, repo.Size(), postFailRepoSize);
    jeeves_assert_eq!(ctx, normalOutcome._Counters._ResultsComputed, 1);
    jeeves_assert!(ctx, normalOutcome._Counters._NodesVisited > 0);
    jeeves_assert!(ctx, normalOutcome._Counters._EdgesTraversed > 0);
});

// 4. Baselines and telemetry for representative workloads
jeeves_test!(Fresco, FrescoWorkloadBaselinesAndTelemetry, |ctx| {
    use crate::fresco::{
        CanonicalPolynomial, Differentiate, EvalLimits, ExprRepos, TensorExpr, TensorShape,
    };
    use crate::silo::Arr;

    let mut repo = ExprRepos::New();
    let x = repo.VarCreate("x".to_string(), true);
    let _y = repo.VarCreate("y".to_string(), true);
    let parsed = repo.ParseExpr("x^2 + 2*x + 1").expect("quadratic parse");

    // Derivative
    let deriv = Differentiate(&mut repo, parsed, x).expect("deriv");
    let poly = CanonicalPolynomial::FromExpr(&repo, parsed).expect("poly");
    jeeves_assert_eq!(ctx, poly.Degree(), 2);

    let bindings = [3.0f64, 4.0f64];
    let bindArr = Arr::from(&bindings);

    let outcome = repo.EvaluateWithLimits(parsed, bindArr, &EvalLimits::default())
                      .unwrap();
    jeeves_assert_eq!(ctx, outcome._Value, 16.0);
    jeeves_assert_eq!(ctx, outcome._Counters._ResultsComputed, 1);

    let derivOutcome = repo.EvaluateWithLimits(deriv, bindArr, &EvalLimits::default())
                           .unwrap();
    jeeves_assert_eq!(ctx, derivOutcome._Value, 8.0); // 2*3 + 2 = 8

    // Tensor matrix multiplication
    let matShape = TensorShape::Matrix(2, 2).unwrap();
    let vecShape = TensorShape::Vector(2).unwrap();
    let mat = TensorExpr::FromRealsSlice(&mut repo, matShape, &[1.0, 2.0, 3.0, 4.0]).unwrap();
    let vec = TensorExpr::FromRealsSlice(&mut repo, vecShape, &[2.0, 3.0]).unwrap();
    let mv = TensorExpr::MatVecMul(&mut repo, &mat, &vec).unwrap();

    let tensorOutcome = repo.EvaluateTensorWithLimits(&mv, Arr::Empty(), &EvalLimits::default())
                            .unwrap();
    jeeves_assert_eq!(ctx, tensorOutcome._Value.Size(), 2);
    jeeves_assert_eq!(ctx, tensorOutcome._Value[0], 8.0); // 1*2 + 2*3 = 8
    jeeves_assert_eq!(ctx, tensorOutcome._Value[1], 18.0); // 3*2 + 4*3 = 18
    jeeves_assert_eq!(ctx, tensorOutcome._Counters._ResultsComputed, 2);
});

// 5. Exact repository transactions, sorted symbol index rollback, and transactional differentiation
jeeves_test!(Fresco, ExactRepositoryTransactionsAndRollback, |ctx| {
    use crate::fresco::{Differentiate, ExprRepos};

    let mut repos = ExprRepos::New();
    let _mmmExpr = repos.VarCreate("mmm".to_string(), true);
    let mmmId = repos.FindVar("mmm");
    jeeves_assert!(ctx, mmmId != u32::MAX);

    let baseExprs = repos.Size();
    let baseVars = repos.SzVar();

    // Speculatively insert lexicographically earlier, middle, later, duplicate, and aggregate names.
    let res = repos.WithTransaction(|txRepos| -> Result<(), &'static str> {
                       let _ = txRepos.VarCreate("aaa_earlier".to_string(), true);
                       let _ = txRepos.VarCreate("mmm_middle".to_string(), true);
                       let _ = txRepos.VarCreate("zzz_later".to_string(), true);
                       let _ = txRepos.VarCreate("mmm".to_string(), false);
                       let _ = txRepos.VectorVarCreate("VecAgg", 3).unwrap();
                       jeeves_assert!(ctx, txRepos.FindVar("aaa_earlier") != u32::MAX);
                       Err("abort speculative names")
                   });
    jeeves_assert!(ctx, res.is_err());
    jeeves_assert_eq!(ctx, repos.Size(), baseExprs);
    jeeves_assert_eq!(ctx, repos.SzVar(), baseVars);
    jeeves_assert_eq!(ctx, repos.FindVarExact("mmm"), mmmId);
    jeeves_assert_eq!(ctx, repos.FindVar("aaa_earlier"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVar("mmm_middle"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVar("zzz_later"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVar("VecAgg[0]"), u32::MAX);

    // Nested transaction: inner commits, outer rolls back
    let outerRes: Result<(), &'static str> =
        repos.WithTransaction(|r| {
                 r.WithTransaction(|inner| -> Result<(), &'static str> {
                      let _ = inner.VarCreate("aaa_inner".to_string(), true);
                      Ok(())
                  })?;
                 Err("outer fails")
             });
    jeeves_assert!(ctx, outerRes.is_err());
    jeeves_assert_eq!(ctx, repos.FindVar("aaa_inner"), u32::MAX);
    jeeves_assert_eq!(ctx, repos.FindVarExact("mmm"), mmmId);

    // Transactional scalar Differentiate: fails on unsupported tan(x) after differentiating x,
    // leaving repository size untouched.
    let xExpr = repos.VarCreate("x".to_string(), true);
    let tanX = repos.FuncCreate("tan".to_string(), xExpr);
    let sumWithTan = repos.AddCreate(xExpr, tanX);
    let sizeBeforeDiff = repos.Size();
    let xVarId = repos.FindVar("x");
    let diffErr = Differentiate(&mut repos, sumWithTan, xVarId);
    jeeves_assert!(ctx, diffErr.is_err());
    jeeves_assert_eq!(ctx, repos.Size(), sizeBeforeDiff);
});

// 6. Bounded, iterative, fallible staged publication
jeeves_test!(Fresco, StagedPublicationBoundedAndFallible, |ctx| {
    use crate::fresco::exprshard::StagedNode;
    use crate::fresco::{ExprParseCtx, ExprRepos, PublishError, PublishLimits};

    // A. Pure observation RootToken() does not implicitly publish
    let mut repos = ExprRepos::New();
    {
        let mut pctx = ExprParseCtx::New(&mut repos);
        let a = pctx.RealCreate(2.0);
        let b = pctx.RealCreate(3.0);
        let root = pctx.AddCreate(a, b);
        pctx._StagedRoot = root;
        jeeves_assert_eq!(ctx, pctx.RootToken(), u32::MAX);
        jeeves_assert!(ctx, !pctx.IsPublished());
        let pubId = pctx.Publish().expect("valid staged publish");
        jeeves_assert_eq!(ctx, pctx.RootToken(), pubId);
        jeeves_assert!(ctx, pctx.IsPublished());
    }

    // B. Invalid staged ID returns error without panic or repository mutation
    let sizeBefore = repos.Size();
    {
        let mut pctx = ExprParseCtx::New(&mut repos);
        let bad = pctx.AddCreate(0, 9999);
        pctx._StagedRoot = bad;
        let err = pctx.Publish();
        jeeves_assert_eq!(ctx, err, Err(PublishError::InvalidStagedId(9999)));
    }
    jeeves_assert_eq!(ctx, repos.Size(), sizeBefore);

    // C. Cycle detection in staged DAG
    {
        let mut pctx = ExprParseCtx::New(&mut repos);
        let n0 = pctx.AddCreate(1, 1);
        let n1 = pctx.AddCreate(n0, n0);
        pctx._Staging[0] = StagedNode::Add(n1, n1);
        pctx._StagedRoot = n0;
        let err = pctx.Publish();
        jeeves_assert!(ctx, matches!(err, Err(PublishError::CycleDetected(_))));
    }
    jeeves_assert_eq!(ctx, repos.Size(), sizeBefore);

    // D. Depth, node, and edge budgets + shared-node preservation
    {
        let mut pctx = ExprParseCtx::New(&mut repos);
        let x = pctx.VarCreate("shared_x".to_string());
        let s0 = pctx.AddCreate(x, x);
        let s1 = pctx.MultCreate(s0, s0);
        pctx._StagedRoot = s1;

        let depthErr = pctx.PublishWithLimits(&PublishLimits { _MaxDepth: 1,
                                                               ..PublishLimits::default() });
        jeeves_assert_eq!(ctx, depthErr, Err(PublishError::DepthExceeded(1)));

        let nodeErr = pctx.PublishWithLimits(&PublishLimits { _MaxNodes: 2,
                                                              ..PublishLimits::default() });
        jeeves_assert_eq!(ctx, nodeErr, Err(PublishError::NodeBudgetExceeded(2)));

        let edgeErr = pctx.PublishWithLimits(&PublishLimits { _MaxEdges: 2,
                                                              ..PublishLimits::default() });
        jeeves_assert_eq!(ctx, edgeErr, Err(PublishError::EdgeBudgetExceeded(2)));
        jeeves_assert_eq!(ctx, pctx._Repos.Size(), sizeBefore);

        // Now publish with valid limits: 3 staged nodes -> 3 repo nodes (sharing preserved!)
        let pubRoot = pctx.Publish().expect("shared publish");
        jeeves_assert!(ctx, pubRoot != u32::MAX);
        jeeves_assert_eq!(ctx, repos.Size(), sizeBefore + 3);
    }
});

// 7. Partial EvalCounters retained on budget, cancellation, and domain failures
jeeves_test!(Fresco, EvaluatorRetainsPartialCountersOnFailure, |ctx| {
    use crate::fresco::{EvalError, EvalLimits, ExprRepos};
    use crate::silo::Arr;

    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".to_string(), true);
    let zero = repos.RealCreate(0.0);
    let div = repos.DivCreate(x, zero);
    let sum = repos.AddCreate(x, div);

    let bindings = [4.0f64];
    let outcome =
        repos.EvaluateOutcomeWithLimits(sum, Arr::from(&bindings), &EvalLimits::default());
    jeeves_assert_eq!(ctx, outcome._Value, Err(EvalError::DivisionByZero));
    jeeves_assert!(ctx, outcome._Counters._NodesVisited >= 4);
    jeeves_assert!(ctx, outcome._Counters._EdgesTraversed >= 3);

    let budgetOutcome = repos.EvaluateOutcomeWithLimits(sum,
                                                        Arr::from(&bindings),
                                                        &EvalLimits { _MaxNodes: 2,
                                                                      ..EvalLimits::default() });
    jeeves_assert!(ctx,
                   matches!(budgetOutcome._Value,
                            Err(EvalError::NodeBudgetExceeded { limit:   2,
                                                                visited: 3, })));
    jeeves_assert_eq!(ctx, budgetOutcome._Counters._NodesVisited, 3);
});

// 8. LS1-LS3 Least-Squares Preparation, Symbolic Jacobian, and Dense Levenberg-Marquardt Solver
jeeves_test!(Fresco, LeastSquaresMvpLs1ThroughLs3Acceptance, |ctx| {
    use crate::fresco::{
        Differentiate, ExprRepos, LeastSquaresLimits, LeastSquaresOptions, LeastSquaresPrepError,
        LeastSquaresProblem, LeastSquaresSpec, LeastSquaresStatus,
    };
    use crate::silo::{Arr, Buff};

    // --- LS1 & LS2: Validation, Transaction Rollback, Scaling, Power Specialization ---
    {
        let mut repos = ExprRepos::New();
        let r0 = repos.ParseExpr("a * x^0 + x^2 * y").unwrap();
        let rBad = repos.ParseExpr("tan(x)").unwrap();
        let repoSizeBefore = repos.Size();

        // Empty residuals rejected without mutating repo
        let errEmpty = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::New(),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        );
        jeeves_assert!(ctx,
                       matches!(errEmpty, Err(LeastSquaresPrepError::EmptyResiduals)));
        jeeves_assert_eq!(ctx, repos.Size(), repoSizeBefore);

        // Overlapping active & fixed variable rejected
        let errOverlap = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::FromArr(Arr::from(&[("x".to_string(), 1.0)])),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        );
        jeeves_assert!(ctx,
                       matches!(errOverlap,
                                Err(LeastSquaresPrepError::OverlappingActiveAndFixed(_))));
        jeeves_assert_eq!(ctx, repos.Size(), repoSizeBefore);

        // Missing fixed binding for 'a' rejected
        let errMissing = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        );
        jeeves_assert!(ctx,
                       matches!(errMissing, Err(LeastSquaresPrepError::MissingBinding(_))));
        jeeves_assert_eq!(ctx, repos.Size(), repoSizeBefore);

        // Unsupported operator in residual rejected cleanly
        let errUnsup = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[rBad])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        );
        jeeves_assert!(ctx,
                       matches!(errUnsup, Err(LeastSquaresPrepError::UnsupportedOperator(_))));
        jeeves_assert_eq!(ctx, repos.Size(), repoSizeBefore);

        // Valid preparation with scaling and x^0 evaluated at x = 0 (no artificial singularity)
        let mut prob = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::FromArr(Arr::from(&[("a".to_string(), 3.0)])),
                _VarScales:      Some(Buff::FromArr(Arr::from(&[2.0, 5.0]))),
                _ResidualScales: Some(Buff::FromArr(Arr::from(&[4.0]))),
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        )
        .expect("prepare scaled problem");

        // Evaluate at x = 0.0, y = 7.0 -> r0 = 3.0 * 1 + 0 = 3.0; q = 4.0 * 3.0 = 12.0; Phi = 72.0
        let sizeAfterPrep = repos.Size();
        let (phi0, _) = prob.EvaluateResiduals(&repos, Arr::from(&[0.0, 7.0]))
                            .unwrap();
        jeeves_assert_eq!(ctx, prob.RawResiduals()[0], 3.0);
        jeeves_assert_eq!(ctx, prob.ScaledResiduals()[0], 12.0);
        jeeves_assert_eq!(ctx, phi0, 72.0);
        // Evaluate Jacobian at x = 0.0, y = 7.0 (x^0 derivative specialized to 0 -> no 0^-1 error)
        prob.EvaluateJacobian(&repos, Arr::from(&[0.0, 7.0]))
            .unwrap();
        jeeves_assert_eq!(ctx, prob.ScaledJacobian()[0], 0.0);
        jeeves_assert_eq!(ctx, prob.ScaledJacobian()[1], 0.0);

        // Evaluate at x = 2.0, y = 3.0 -> dr0/dx = 2*2*3 = 12 -> scaled = 4 * 12 * 2 = 96;
        // dr0/dy = 2^2 = 4 -> scaled = 4 * 4 * 5 = 80
        prob.EvaluateJacobian(&repos, Arr::from(&[2.0, 3.0]))
            .unwrap();
        jeeves_assert_eq!(ctx, prob.ScaledJacobian()[0], 96.0);
        jeeves_assert_eq!(ctx, prob.ScaledJacobian()[1], 80.0);
        jeeves_assert_eq!(ctx, repos.Size(), sizeAfterPrep); // Repeated eval adds no nodes

        // Check symbolic derivative matches Differentiate and finite difference
        let xId = repos.FindVar("x");
        let dx = Differentiate(&mut repos, r0, xId).unwrap();
        let refVal = repos.EvaluateNamed(dx, Arr::from(&[("a", 3.0), ("x", 2.0), ("y", 3.0)]))
                          .unwrap();
        jeeves_assert_eq!(ctx, refVal, 12.0);
    }

    // --- LS3 Fixture 1: Unique linear root [x+y-3, x-y-1] -> (2, 1) ---
    {
        let mut repos = ExprRepos::New();
        let r0 = repos.ParseExpr("x + y - 3").unwrap();
        let r1 = repos.ParseExpr("x - y - 1").unwrap();
        let mut prob = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0, r1])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let res = prob.Solve(&repos, Arr::from(&[0.0, 0.0]));
        jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::ResidualSatisfied);
        jeeves_assert!(ctx, (res._BestX[0] - 2.0).abs() < 1e-8);
        jeeves_assert!(ctx, (res._BestX[1] - 1.0).abs() < 1e-8);
    }

    // --- LS3 Fixture 2: Inconsistent residuals [x-1, x-3] -> stationary x = 2 ---
    {
        let mut repos = ExprRepos::New();
        let r0 = repos.ParseExpr("x - 1").unwrap();
        let r1 = repos.ParseExpr("x - 3").unwrap();
        let mut prob = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0, r1])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let res = prob.Solve(&repos, Arr::from(&[10.0]));
        jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::Stationary);
        jeeves_assert!(ctx, (res._BestX[0] - 2.0).abs() < 1e-8);
    }

    // --- LS3 Fixture 3: Weighted inconsistent residuals [x-1, x-3] with S=[1, 2] -> x = 2.6 ---
    {
        let mut repos = ExprRepos::New();
        let r0 = repos.ParseExpr("x - 1").unwrap();
        let r1 = repos.ParseExpr("x - 3").unwrap();
        let mut prob = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0, r1])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: Some(Buff::FromArr(Arr::from(&[1.0, 2.0]))),
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let res = prob.Solve(&repos, Arr::from(&[0.0]));
        jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::Stationary);
        jeeves_assert!(ctx, (res._BestX[0] - 2.6).abs() < 1e-8);
    }

    // --- LS3 Fixture 4: Rosenbrock [10*(y - x^2), 1 - x] from (-1.2, 1.0) -> (1, 1) ---
    {
        let mut repos = ExprRepos::New();
        let r0 = repos.ParseExpr("10 * (y - x^2)").unwrap();
        let r1 = repos.ParseExpr("1 - x").unwrap();
        let mut prob = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0, r1])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let res = prob.Solve(&repos, Arr::from(&[-1.2, 1.0]));
        jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::ResidualSatisfied);
        jeeves_assert!(ctx, (res._BestX[0] - 1.0).abs() < 1e-8);
        jeeves_assert!(ctx, (res._BestX[1] - 1.0).abs() < 1e-8);
        jeeves_assert!(ctx, res._Counters._AcceptedIterations > 0);
    }

    // --- LS3 Fixture 5: Underdetermined, Redundant, and Budget-Exhausted ---
    {
        let mut repos = ExprRepos::New();
        let rUnder = repos.ParseExpr("x + y - 3").unwrap();
        let mut probUnder = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[rUnder])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let resUnder = probUnder.Solve(&repos, Arr::from(&[0.0, 0.0]));
        jeeves_assert_eq!(ctx, resUnder._Status, LeastSquaresStatus::ResidualSatisfied);
        jeeves_assert!(ctx,
                       ((resUnder._BestX[0] + resUnder._BestX[1]) - 3.0).abs() < 1e-8);

        // Exhausted budget on Rosenbrock with MaxIterations = 1
        let r0 = repos.ParseExpr("10 * (y - x^2)").unwrap();
        let r1 = repos.ParseExpr("1 - x").unwrap();
        let mut probBudget = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[r0, r1])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions {
                    _MaxIterations: 1,
                    ..LeastSquaresOptions::default()
                },
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let resBudget = probBudget.Solve(&repos, Arr::from(&[-1.2, 1.0]));
        jeeves_assert_eq!(ctx,
                          resBudget._Status,
                          LeastSquaresStatus::AcceptedProgressBudgetExhausted);
        jeeves_assert_eq!(ctx, resBudget._Counters._AcceptedIterations, 1);

        // Invalid-domain trial handling: ln(x) - 1 starting at x = 0.5 with large initial step
        let rLog = repos.ParseExpr("ln(x) - 1").unwrap();
        let mut probLog = LeastSquaresProblem::Prepare(
            &mut repos,
            LeastSquaresSpec {
                _ResidualRoots:  Buff::FromArr(Arr::from(&[rLog])),
                _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string()])),
                _FixedBindings:  Buff::New(),
                _VarScales:      None,
                _ResidualScales: None,
                _Options:        LeastSquaresOptions::default(),
                _Limits:         LeastSquaresLimits::default(),
            },
        ).unwrap();
        let resLog = probLog.Solve(&repos, Arr::from(&[0.5]));
        jeeves_assert_eq!(ctx, resLog._Status, LeastSquaresStatus::ResidualSatisfied);
        jeeves_assert!(ctx, (resLog._BestX[0] - std::f64::consts::E).abs() < 1e-8);
    }
});

// 9. LS4 Compiled Multi-Root Evaluation & LS5 Forward/Reverse Automatic Differentiation
jeeves_test!(
             Fresco,
             CompiledEvalAndAutomaticDifferentiationLs4Ls5,
             |ctx| {
                 use crate::fresco::{
                     AdError, CompileError, CompileLimits, CompiledProgram, DerivativeBackend,
                     Differentiate, ExprRepos, LeastSquaresLimits, LeastSquaresOptions,
                     LeastSquaresProblem, LeastSquaresSpec, LeastSquaresStatus,
                 };
                 use crate::silo::{Arr, Buff};

                 // --- LS4: Compilation, Shared Execution, Root Order, Lazy Rejection, Rollback Isolation ---
                 {
                     let mut repos = ExprRepos::New();
                     let x = repos.VarCreate("x".to_string(), true);
                     let y = repos.VarCreate("y".to_string(), true);
                     let s = repos.AddCreate(x, y);
                     let sq = repos.MultCreate(s, s);
                     let prod = repos.MultCreate(sq, sq); // (x + y)^4 via shared DAG (5 unique nodes)

                     let cp = repos.Checkpoint();
                     let r0 = prod;
                     let one = repos.RealCreate(1.0);
                     let r1 = repos.AddCreate(x, one);
                     // Repeated root and specific order: [r1, r0, r1]
                     let prog = CompiledProgram::Compile(
            &repos,
            Arr::from(&[r1, r0, r1]),
            &CompileLimits::default(),
        )
        .expect("compile shared multi-root DAG");

                     // Shared nodes compiled once: r0 has 5 nodes (x, y, s, sq, prod) + r1 has 2 new (1.0, x+1) = 7 ops
                     jeeves_assert_eq!(ctx, prog.OpCount(), 7);
                     jeeves_assert_eq!(ctx, prog.RootCount(), 3);

                     // Rollback source repository completely: owned CompiledProgram remains valid and accurate!
                     repos.Rollback(cp);
                     let mut ws = prog.AllocWorkspace();
                     ws.SetInputs(Arr::from(&[2.0, 3.0])).unwrap();
                     let out = ws.Evaluate(&prog).unwrap();
                     jeeves_assert_eq!(ctx, out[0], 3.0); // r1 = 2 + 1
                     jeeves_assert_eq!(ctx, out[1], 625.0); // r0 = (2 + 3)^4
                     jeeves_assert_eq!(ctx, out[2], 3.0); // r1 repeated

                     // Repeated evaluation with updated input
                     ws.SetInput(0, 1.0).unwrap();
                     let out2 = ws.Evaluate(&prog).unwrap();
                     jeeves_assert_eq!(ctx, out2[0], 2.0);
                     jeeves_assert_eq!(ctx, out2[1], 256.0); // (1 + 3)^4

                     // Lazy Cond node is rejected at compile time (retained in reference evaluator)
                     let mut lazyRepo = ExprRepos::New();
                     let condExpr = lazyRepo.ParseExpr("if (x > 0) x else 0").unwrap();
                     let lazyErr = CompiledProgram::Compile(&lazyRepo,
                                                            Arr::from(&[condExpr]),
                                                            &CompileLimits::default());
                     jeeves_assert!(ctx,
                                    matches!(lazyErr, Err(CompileError::UnsupportedLazyNode(_))));
                 }

                 // --- LS5: Forward JVP, Reverse VJP, Adjoint Identity, Stale Primal, & Solver Parity ---
                 {
                     let mut repos = ExprRepos::New();
                     // Nonlinear shared expressions with repeated operands & roots:
                     // r0 = x * x + sin(x * y)
                     // r1 = exp(y) / (1 + x^2)
                     // r2 = r0 (repeated root!)
                     let r0 = repos.ParseExpr("x * x + sin(x * y)").unwrap();
                     let r1 = repos.ParseExpr("exp(y) / (1 + x^2)").unwrap();
                     let xId = repos.FindVar("x");
                     let yId = repos.FindVar("y");

                     let prog = CompiledProgram::Compile(&repos,
                                                         Arr::from(&[r0, r1, r0]),
                                                         &CompileLimits::default()).unwrap();
                     let mut ws = prog.AllocWorkspace();

                     // Stale primal check before Evaluate()
                     let mut jvpOut = [0.0f64; 3];
                     let mut jvpOutArr = crate::silo::MutArr::from(&mut jvpOut[..]);
                     let staleErr = ws.ForwardJvp(&prog, Arr::from(&[1.0, 0.0]), &mut jvpOutArr);
                     jeeves_assert!(ctx, matches!(staleErr, Err(AdError::StalePrimal { .. })));

                     // Evaluate primal at (x = 1.5, y = -0.4)
                     let xVal = 1.5f64;
                     let yVal = -0.4f64;
                     ws.SetInputs(Arr::from(&[xVal, yVal])).unwrap();
                     let primals = ws.Evaluate(&prog).unwrap();
                     let ref0 = repos.Evaluate(r0, Arr::from(&[xVal, yVal])).unwrap();
                     let ref1 = repos.Evaluate(r1, Arr::from(&[xVal, yVal])).unwrap();
                     jeeves_assert!(ctx, (primals[0] - ref0).abs() < 1e-12);
                     jeeves_assert!(ctx, (primals[1] - ref1).abs() < 1e-12);
                     jeeves_assert!(ctx, (primals[2] - ref0).abs() < 1e-12);

                     // Assemble dense 3x2 Jacobians via Forward AD and Reverse AD
                     let mut seedVar = [0.0f64; 2];
                     let mut seedRes = [0.0f64; 3];
                     let mut jvpBuf = [0.0f64; 3];
                     let mut vjpBuf = [0.0f64; 2];
                     let mut jacFwd = [0.0f64; 6];
                     let mut jacRev = [0.0f64; 6];

                     ws.AssembleJacobianForward(&prog,
                                                Arr::from(&[xId, yId]),
                                                crate::silo::MutArr::from(&mut seedVar[..]),
                                                crate::silo::MutArr::from(&mut jvpBuf[..]),
                                                crate::silo::MutArr::from(&mut jacFwd[..]))
                       .unwrap();

                     ws.AssembleJacobianReverse(&prog,
                                                Arr::from(&[xId, yId]),
                                                crate::silo::MutArr::from(&mut seedRes[..]),
                                                crate::silo::MutArr::from(&mut vjpBuf[..]),
                                                crate::silo::MutArr::from(&mut jacRev[..]))
                       .unwrap();

                     // Compare Forward AD, Reverse AD, Symbolic, and Central Finite-Difference
                     let dr0_dx = Differentiate(&mut repos, r0, xId).unwrap();
                     let dr0_dy = Differentiate(&mut repos, r0, yId).unwrap();
                     let dr1_dx = Differentiate(&mut repos, r1, xId).unwrap();
                     let dr1_dy = Differentiate(&mut repos, r1, yId).unwrap();
                     let sym = [repos.Evaluate(dr0_dx, Arr::from(&[xVal, yVal])).unwrap(),
                                repos.Evaluate(dr0_dy, Arr::from(&[xVal, yVal])).unwrap(),
                                repos.Evaluate(dr1_dx, Arr::from(&[xVal, yVal])).unwrap(),
                                repos.Evaluate(dr1_dy, Arr::from(&[xVal, yVal])).unwrap(),
                                repos.Evaluate(dr0_dx, Arr::from(&[xVal, yVal])).unwrap(),
                                repos.Evaluate(dr0_dy, Arr::from(&[xVal, yVal])).unwrap()];

                     let mut k = 0usize;
                     while k < 6 {
                         jeeves_assert!(ctx, (jacFwd[k] - sym[k]).abs() < 1e-12);
                         jeeves_assert!(ctx, (jacRev[k] - sym[k]).abs() < 1e-12);
                         k += 1;
                     }

                     // Adjoint identity: dot(u, J*v) == dot(J^T * u, v)
                     let u = [0.7f64, -1.3, 2.1];
                     let v = [1.1f64, -0.8];
                     let mut jvpMut = crate::silo::MutArr::from(&mut jvpBuf[..]);
                     let mut vjpMut = crate::silo::MutArr::from(&mut vjpBuf[..]);
                     ws.ForwardJvp(&prog, Arr::from(&v), &mut jvpMut).unwrap();
                     ws.ReverseVjp(&prog, Arr::from(&u), &mut vjpMut).unwrap();
                     let dotUJv = u[0] * jvpMut[0] + u[1] * jvpMut[1] + u[2] * jvpMut[2];
                     let dotJtUV = vjpMut[0] * v[0] + vjpMut[1] * v[1];
                     jeeves_assert!(ctx, (dotUJv - dotJtUV).abs() < 1e-12);

                     // ResetPrimal invalidates primal generation until Evaluate() is re-run
                     ws.ResetPrimal();
                     let afterReset = ws.ReverseVjp(&prog, Arr::from(&u), &mut vjpMut);
                     jeeves_assert!(ctx, matches!(afterReset, Err(AdError::StalePrimal { .. })));

                     // Solver parity on Rosenbrock across Symbolic, ForwardAd, and ReverseAd
                     let rb0 = repos.ParseExpr("10 * (y - x^2)").unwrap();
                     let rb1 = repos.ParseExpr("1 - x").unwrap();
                     let backends = [DerivativeBackend::Symbolic,
                                     DerivativeBackend::ForwardAd,
                                     DerivativeBackend::ReverseAd];
                     let mut bIdx = 0usize;
                     while bIdx < backends.len() {
                         let mut prob = LeastSquaresProblem::Prepare(
                &mut repos,
                LeastSquaresSpec {
                    _ResidualRoots:  Buff::FromArr(Arr::from(&[rb0, rb1])),
                    _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
                    _FixedBindings:  Buff::New(),
                    _VarScales:      None,
                    _ResidualScales: None,
                    _Options:        LeastSquaresOptions {
                        _DerivativeBackend: backends[bIdx],
                        ..LeastSquaresOptions::default()
                    },
                    _Limits:         LeastSquaresLimits::default(),
                },
            )
            .unwrap();
                         let res = prob.Solve(&repos, Arr::from(&[-1.2, 1.0]));
                         jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::ResidualSatisfied);
                         jeeves_assert!(ctx, (res._BestX[0] - 1.0).abs() < 1e-8);
                         jeeves_assert!(ctx, (res._BestX[1] - 1.0).abs() < 1e-8);
                         bIdx += 1;
                     }
                 }
             }
);

//-------------------------------------------------------------------------------------------------
// Interactive XplrExample Showcase Suite for Fascia
//-------------------------------------------------------------------------------------------------

// Build symbolic parsing doc
fn build_symbolic_parsing_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::Stash;
    let mut repos = ExprRepos::New();
    let f = repos.ParseExpr("(x + 1)^2 + 2*(x + 1)")?;
    let g = repos.ParseExpr("sin(x * y) / (1 + x^2)")?;
    let poly = repos.ParseExpr("2*x^3 - 5*x^2 + 3*x - 1")?;
    let trig = repos.ParseExpr("sin(x)^2 + cos(x)^2")?;
    let x = repos.VarCreate("x".into(), true);
    let zero = repos.RealCreate(0.0);
    let neg_x = repos.ParseExpr("-x")?;
    let sq_x = repos.ParseExpr("x^2 + 1")?;
    let cond = repos.LogicCreate(LogicOp::Gt, x, zero);
    let piecewise = repos.CondCreate(cond, sq_x, neg_x);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("quadratic_dag", f));
    roots.Push(FrescoRoot::Scalar("rational_trig", g));
    roots.Push(FrescoRoot::Scalar("cubic_poly", poly));
    roots.Push(FrescoRoot::Scalar("pythagorean_id", trig));
    roots.Push(FrescoRoot::Scalar("piecewise_cond", piecewise));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, SymbolicParsingAndDag, XplrExample, |ctx| {
    use crate::fenst::{FrescoExampleXplr, FrescoTextLeaf};

    let mut repos = ExprRepos::New();
    let f = repos.ParseExpr("(x + 1)^2 + 2*(x + 1)")?;
    let checkpoint = repos.Checkpoint();
    let temp = repos.ParseExpr("x^5 - 3*x + 7")?;
    jeeves_assert!(ctx, repos.IsValidExprId(temp));
    repos.Rollback(checkpoint);

    let eval_f = repos.EvaluateNamed(f, Arr::from(&[("x", 2.0)]))
                      .map_err(|e| format!("{:?}", e))?;
    jeeves_assert!(ctx, (eval_f - 15.0).abs() < 1e-10);
    let doc = build_symbolic_parsing_doc()?;
    let flux_json = format!("{}", doc.Repos() as &dyn IFluxExportSource);

    let summary = format!("Parsed {} shared DAG roots (polynomials, trig, piecewise conditionals) with checkpoint/rollback.\nEvaluated f(2.0) = {:.6} (expected 15.0)\nFlux JSON size: {} bytes",
                          doc.RootCount(),
                          eval_f,
                          flux_json.len(),);
    return Ok(Box::new(FrescoExampleXplr::New(
        "Symbolic Parsing, DAG & Conditionals",
        "example://Fresco/SymbolicParsingAndDag",
        "Demonstrates ExprParseCtx, shared ExprRepos DAG, polynomials, piecewise conditionals, checkpoints, and Flux JSON export.",
        doc.RootCount(),
        build_symbolic_parsing_doc,
        vec![
            FrescoTextLeaf::New(
                "ParseSummary.txt",
                "example://Fresco/SymbolicParsingAndDag/ParseSummary.txt",
                "txt",
                summary,
            ),
            FrescoTextLeaf::New(
                "FluxAstExport.json",
                "example://Fresco/SymbolicParsingAndDag/FluxAstExport.json",
                "json",
                flux_json,
            ),
        ],
    )));
});

// Build polynomials doc
fn build_polynomials_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::Stash;
    let mut repos = ExprRepos::New();
    let poly = repos.ParseExpr("2*x^3 - 5*x^2 + 3*x - 1")?;
    let trig = repos.ParseExpr("sin(x)^2 + cos(x)^2")?;
    let exp_log = repos.ParseExpr("exp(-0.5*x) * log(1 + x^2)")?;
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("cubic_poly", poly));
    roots.Push(FrescoRoot::Scalar("pythagorean_id", trig));
    roots.Push(FrescoRoot::Scalar("damped_log", exp_log));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, PolynomialsAndFunctions, |ctx| {
    let mut repos = ExprRepos::New();
    let trig = repos.ParseExpr("sin(x)^2 + cos(x)^2").unwrap();
    let trig_val = repos.EvaluateNamed(trig, Arr::from(&[("x", 1.25)]))
                        .unwrap();
    jeeves_assert!(ctx, (trig_val - 1.0).abs() < 1e-12);
    let doc = build_polynomials_doc().unwrap();
    jeeves_assert_eq!(ctx, doc.RootCount(), 3);
});

// Build logic doc
fn build_logic_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::Stash;
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".into(), true);
    let zero = repos.RealCreate(0.0);
    let one = repos.RealCreate(1.0);
    let neg_x = repos.ParseExpr("-x")?;
    let sq_x = repos.ParseExpr("x^2 + 1")?;
    let cond = repos.LogicCreate(LogicOp::Gt, x, zero);
    let piecewise = repos.CondCreate(cond, sq_x, neg_x);
    let ge_one = repos.LogicCreate(LogicOp::Ge, x, one);
    let clamped = repos.CondCreate(ge_one, one, piecewise);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("piecewise", piecewise));
    roots.Push(FrescoRoot::Scalar("clamped", clamped));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, LogicAndConditionals, |ctx| {
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".into(), true);
    let zero = repos.RealCreate(0.0);
    let neg_x = repos.ParseExpr("-x").unwrap();
    let sq_x = repos.ParseExpr("x^2 + 1").unwrap();
    let cond = repos.LogicCreate(LogicOp::Gt, x, zero);
    let piecewise = repos.CondCreate(cond, sq_x, neg_x);

    let v_neg = repos.EvaluateNamed(piecewise, Arr::from(&[("x", -3.0)]))
                     .unwrap();
    jeeves_assert!(ctx, (v_neg - 3.0).abs() < 1e-12);

    let v_pos = repos.EvaluateNamed(piecewise, Arr::from(&[("x", 2.0)]))
                     .unwrap();
    jeeves_assert!(ctx, (v_pos - 5.0).abs() < 1e-12);
    let doc = build_logic_doc().unwrap();
    jeeves_assert_eq!(ctx, doc.RootCount(), 2);
});

// Build tensors doc
fn build_tensors_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::{Buff, Stash};
    let mut repos = ExprRepos::New();
    let vec_shape = TensorShape::Vector(3).map_err(|e| format!("{:?}", e))?;
    let mat_shape = TensorShape::Matrix(2, 2).map_err(|e| format!("{:?}", e))?;
    let v0 = repos.ParseExpr("x")?;
    let v1 = repos.ParseExpr("y")?;
    let v2 = repos.ParseExpr("z")?;
    let m00 = repos.ParseExpr("cos(theta)")?;
    let m01 = repos.ParseExpr("-sin(theta)")?;
    let m10 = repos.ParseExpr("sin(theta)")?;
    let m11 = repos.ParseExpr("cos(theta)")?;
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Tensor("position_vec",
                                  vec_shape,
                                  Buff::FromArr(Arr::from(&[v0, v1, v2]))));
    roots.Push(FrescoRoot::Tensor("rotation_2d",
                                  mat_shape,
                                  Buff::FromArr(Arr::from(&[m00, m01, m10, m11]))));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, TensorsAndShapes, |ctx| {
    let vec_shape = TensorShape::Vector(3).unwrap();
    let mat_shape = TensorShape::Matrix(2, 2).unwrap();
    jeeves_assert_eq!(ctx, vec_shape.Rank(), 1);
    jeeves_assert_eq!(ctx, mat_shape.Rank(), 2);
    let doc = build_tensors_doc().unwrap();
    jeeves_assert_eq!(ctx, doc.RootCount(), 2);
});

// Build diff doc
fn build_diff_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::fresco::Differentiate;
    use crate::silo::{Buff, Stash};
    let mut repos = ExprRepos::New();
    let f0 = repos.ParseExpr("x^2 * y + sin(x)")?;
    let f1 = repos.ParseExpr("exp(x * y) - y^2")?;
    let x = repos.FindVar("x");
    let y = repos.FindVar("y");
    let df0_dx = Differentiate(&mut repos, f0, x).map_err(|e| format!("{:?}", e))?;
    let df0_dy = Differentiate(&mut repos, f0, y).map_err(|e| format!("{:?}", e))?;
    let df1_dx = Differentiate(&mut repos, f1, x).map_err(|e| format!("{:?}", e))?;
    let df1_dy = Differentiate(&mut repos, f1, y).map_err(|e| format!("{:?}", e))?;
    let jac_shape = TensorShape::Matrix(2, 2).map_err(|e| format!("{:?}", e))?;
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("f0", f0));
    roots.Push(FrescoRoot::Scalar("df0_dx", df0_dx));
    roots.Push(FrescoRoot::Scalar("df0_dy", df0_dy));
    roots.Push(FrescoRoot::Tensor("jacobian",
                                  jac_shape,
                                  Buff::FromArr(Arr::from(&[df0_dx, df0_dy, df1_dx, df1_dy]))));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, SymbolicDiffAndJacobian, |ctx| {
    use crate::fresco::Differentiate;

    let mut repos = ExprRepos::New();
    let f0 = repos.ParseExpr("x^2 * y + sin(x)").unwrap();
    let f1 = repos.ParseExpr("exp(x * y) - y^2").unwrap();
    let x = repos.FindVar("x");
    let y = repos.FindVar("y");

    let df0_dx = Differentiate(&mut repos, f0, x).unwrap();
    let df1_dy = Differentiate(&mut repos, f1, y).unwrap();
    jeeves_assert!(ctx, repos.IsValidExprId(df1_dy));

    let val_df0_dx = repos.EvaluateNamed(df0_dx, Arr::from(&[("x", 0.0), ("y", 1.0)]))
                          .unwrap();
    jeeves_assert!(ctx, (val_df0_dx - 1.0).abs() < 1e-12);
    let doc = build_diff_doc().unwrap();
    jeeves_assert_eq!(ctx, doc.RootCount(), 4);
});

// Build compiled doc
fn build_compiled_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::Stash;
    let mut repos = ExprRepos::New();
    let f = repos.ParseExpr("(x^2 + y^2) * exp(-x)")?;
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("compiled_target", f));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, CompiledProgramAndAd, |ctx| {
    use crate::fresco::{CompileLimits, CompiledProgram};

    let mut repos = ExprRepos::New();
    let f = repos.ParseExpr("(x^2 + y^2) * exp(-x)").unwrap();
    let x = repos.VarCreate("x".into(), true);
    let y = repos.VarCreate("y".into(), true);

    let prog =
        CompiledProgram::Compile(&repos, Arr::from(&[f]), &CompileLimits::default()).unwrap();
    let mut ws = prog.AllocWorkspace();
    let mut inputs = vec![0.0; prog.VarCount() as usize];
    let x_idx = repos.TryAt::<VarExpr>(x).unwrap().VarIndex() as usize;
    let y_idx = repos.TryAt::<VarExpr>(y).unwrap().VarIndex() as usize;
    inputs[x_idx] = 1.0;
    inputs[y_idx] = 2.0;
    ws.SetInputs(Arr::from(inputs.as_slice())).unwrap();
    let outs = ws.Evaluate(&prog).unwrap();
    let expected = 5.0 * (-1.0f64).exp();
    jeeves_assert!(ctx, (outs[0] - expected).abs() < 1e-12);
    let doc = build_compiled_doc().unwrap();
    jeeves_assert_eq!(ctx, doc.RootCount(), 1);
});

// Build tensors and calculus doc
fn build_tensors_and_calculus_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::fresco::Differentiate;
    use crate::silo::{Buff, Stash};
    let mut repos = ExprRepos::New();
    let vec_shape = TensorShape::Vector(3).map_err(|e| format!("{:?}", e))?;
    let mat_shape = TensorShape::Matrix(2, 2).map_err(|e| format!("{:?}", e))?;
    let v0 = repos.ParseExpr("x")?;
    let v1 = repos.ParseExpr("y")?;
    let v2 = repos.ParseExpr("z")?;
    let f0 = repos.ParseExpr("x^2 * y + sin(x)")?;
    let f1 = repos.ParseExpr("exp(x * y) - y^2")?;
    let x = repos.FindVar("x");
    let y = repos.FindVar("y");
    let df0_dx = Differentiate(&mut repos, f0, x).map_err(|e| format!("{:?}", e))?;
    let df0_dy = Differentiate(&mut repos, f0, y).map_err(|e| format!("{:?}", e))?;
    let df1_dx = Differentiate(&mut repos, f1, x).map_err(|e| format!("{:?}", e))?;
    let df1_dy = Differentiate(&mut repos, f1, y).map_err(|e| format!("{:?}", e))?;
    let compiled_target = repos.ParseExpr("(x^2 + y^2) * exp(-x)")?;

    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Tensor("position_vec",
                                  vec_shape,
                                  Buff::FromArr(Arr::from(&[v0, v1, v2]))));
    roots.Push(FrescoRoot::Scalar("f0", f0));
    roots.Push(FrescoRoot::Scalar("f1", f1));
    roots.Push(FrescoRoot::Tensor("jacobian_2x2",
                                  mat_shape,
                                  Buff::FromArr(Arr::from(&[df0_dx, df0_dy, df1_dx, df1_dy]))));
    roots.Push(FrescoRoot::Scalar("compiled_target", compiled_target));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, TensorsAndDifferentialCalculus, XplrExample, |ctx| {
    use crate::fenst::{FrescoExampleXplr, FrescoTextLeaf};
    use crate::fresco::{CompileLimits, CompiledProgram, Differentiate};

    let mut repos = ExprRepos::New();
    let f0 = repos.ParseExpr("x^2 * y + sin(x)")?;
    let x = repos.FindVar("x");
    let df0_dx = Differentiate(&mut repos, f0, x).map_err(|e| format!("{:?}", e))?;
    let val_df0_dx = repos.EvaluateNamed(df0_dx, Arr::from(&[("x", 0.0), ("y", 1.0)]))
                          .map_err(|e| format!("{:?}", e))?;
    jeeves_assert!(ctx, (val_df0_dx - 1.0).abs() < 1e-12);

    let f_comp = repos.ParseExpr("(x^2 + y^2) * exp(-x)")?;
    let x_var = repos.VarCreate("x".into(), true);
    let y_var = repos.VarCreate("y".into(), true);
    let prog = CompiledProgram::Compile(&repos, Arr::from(&[f_comp]), &CompileLimits::default())
        .map_err(|e| format!("{:?}", e))?;
    let mut ws = prog.AllocWorkspace();
    let mut inputs = vec![0.0; prog.VarCount() as usize];
    inputs[repos.TryAt::<VarExpr>(x_var).unwrap().VarIndex() as usize] = 1.0;
    inputs[repos.TryAt::<VarExpr>(y_var).unwrap().VarIndex() as usize] = 2.0;
    ws.SetInputs(Arr::from(inputs.as_slice()))
      .map_err(|e| format!("{:?}", e))?;
    let outs = ws.Evaluate(&prog).map_err(|e| format!("{:?}", e))?;
    let doc = build_tensors_and_calculus_doc()?;

    return Ok(Box::new(FrescoExampleXplr::New(
        "Tensors & Differential Calculus",
        "example://Fresco/TensorsAndDifferentialCalculus",
        "Demonstrates TensorShape roots, symbolic 2x2 Jacobian differentiation, and CompiledProgram bytecode evaluation.",
        doc.RootCount(),
        build_tensors_and_calculus_doc,
        vec![FrescoTextLeaf::New(
            "CalculusSummary.txt",
            "example://Fresco/TensorsAndDifferentialCalculus/CalculusSummary.txt",
            "txt",
            format!(
                "Roots: {}\ndf0/dx at (0, 1) = {:.12}\nCompiledProgram ops: {}, Eval(1.0, 2.0) = {:.12}",
                doc.RootCount(), val_df0_dx, prog.OpCount(), outs[0]
            ),
        )],
    )));
});

// Build least squares doc
fn build_least_squares_doc() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::silo::Stash;
    let mut repos = ExprRepos::New();
    let rb0 = repos.ParseExpr("10 * (y - x^2)")?;
    let rb1 = repos.ParseExpr("1 - x")?;
    let obj = repos.ParseExpr("100 * (y - x^2)^2 + (1 - x)^2")?;
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("rosenbrock_r0", rb0));
    roots.Push(FrescoRoot::Scalar("rosenbrock_r1", rb1));
    roots.Push(FrescoRoot::Scalar("objective", obj));
    return FrescoDocument::New(repos, roots.IntoBuff()).map_err(|e| e.to_string());
}

jeeves_test!(Fresco, LeastSquaresOptimization, XplrExample, |ctx| {
    use crate::fenst::{FrescoExampleXplr, FrescoTextLeaf};
    use crate::fresco::{
        DerivativeBackend, LeastSquaresLimits, LeastSquaresOptions, LeastSquaresProblem,
        LeastSquaresSpec, LeastSquaresStatus,
    };
    use crate::silo::Buff;

    let mut repos = ExprRepos::New();
    let rb0 = repos.ParseExpr("10 * (y - x^2)")?;
    let rb1 = repos.ParseExpr("1 - x")?;
    let mut prob = LeastSquaresProblem::Prepare(
        &mut repos,
        LeastSquaresSpec {
            _ResidualRoots:  Buff::FromArr(Arr::from(&[rb0, rb1])),
            _ActiveVars:     Buff::FromArr(Arr::from(&["x".to_string(), "y".to_string()])),
            _FixedBindings:  Buff::New(),
            _VarScales:      None,
            _ResidualScales: None,
            _Options:        LeastSquaresOptions {
                _DerivativeBackend: DerivativeBackend::ReverseAd,
                ..LeastSquaresOptions::default()
            },
            _Limits:         LeastSquaresLimits::default(),
        },
    )
    .map_err(|e| format!("{:?}", e))?;

    let res = prob.Solve(&repos, Arr::from(&[-1.2, 1.0]));
    jeeves_assert_eq!(ctx, res._Status, LeastSquaresStatus::ResidualSatisfied);
    jeeves_assert!(ctx, (res._BestX[0] - 1.0).abs() < 1e-8);
    jeeves_assert!(ctx, (res._BestX[1] - 1.0).abs() < 1e-8);
    let doc = build_least_squares_doc()?;

    let trace = format!("Status: {:?}\nBest x: [{:.8}, {:.8}]\nObjective: {:.3e}\nIterations: {}\nResidual Evals: {}",
                        res._Status,
                        res._BestX[0],
                        res._BestX[1],
                        res._Objective,
                        res._Counters._AcceptedIterations,
                        res._Counters._ResidualEvals,);
    return Ok(Box::new(FrescoExampleXplr::New(
        "Least Squares Optimization",
        "example://Fresco/LeastSquaresOptimization",
        "Demonstrates Levenberg-Marquardt nonlinear least-squares solving on Rosenbrock with Reverse AD.",
        doc.RootCount(),
        build_least_squares_doc,
        vec![FrescoTextLeaf::New(
            "FitMetrics.txt",
            "example://Fresco/LeastSquaresOptimization/FitMetrics.txt",
            "txt",
            trace,
        )],
    )));
});

//-------------------------------------------------------------------------------------------------

// Build plotting document
#[cfg(feature = "desktop")]
fn BuildPlottingDocument() -> Result<crate::fenst::FrescoDocument, String>
{
    use crate::fenst::{FrescoDocument, FrescoRoot};

    let mut repos = ExprRepos::New();
    let ripple = repos.ParseExpr("cos(x) * sin(y) * exp(-0.1*(x^2 + y^2))")?;
    let sine = repos.ParseExpr("sin(2*x) * exp(-0.15*x^2)")?;
    let cosine = repos.ParseExpr("cos(x) / (1 + 0.2*x^2)")?;
    return FrescoDocument::New( repos, crate::Buff![
        FrescoRoot::Scalar( "ripple_surface", ripple),
        FrescoRoot::Scalar( "damped_sine", sine),
        FrescoRoot::Scalar( "lorentzian_cos", cosine),
    ]).map_err( |error| error.to_string());
}

#[cfg(feature = "desktop")]
jeeves_test!(Fresco, FunctionPlotting2dAnd3d, XplrExample, |ctx| {
    use crate::fascia::plot2d::SampleFrescoPlot2d;
    use crate::fascia::plot3d::SampleFrescoSurface3d;
    use crate::fenst::fresco_resource::FRESCO_PLOTTING_URI;
    use crate::fenst::{FrescoExampleXplr, FrescoTextLeaf};

    let doc = BuildPlottingDocument()?;
    let curves = SampleFrescoPlot2d(&doc, -5.0, 5.0, 32)?;
    let surface = SampleFrescoSurface3d(&doc, 0, (-3.0, 3.0), (-3.0, 3.0), 8)?;
    jeeves_assert_eq!(ctx, curves.len(), 3);
    jeeves_assert!(ctx, surface.FaceCount() > 0);

    return Ok(Box::new(FrescoExampleXplr::New("Function plotting in 2D and 3D",
                                              FRESCO_PLOTTING_URI,
                                              "Compare damped sine and cosine curves, then inspect the ripple surface.",
                                              doc.RootCount(),
                                              BuildPlottingDocument,
                                              vec![FrescoTextLeaf::New("PlotInfo.txt",
                                                                       format!("{FRESCO_PLOTTING_URI}/PlotInfo.txt"),
                                                                       "txt",
                                                                       "Plot 2D compares the curves and the y=1 slice of the ripple. Select ripple_surface and choose Plot 3D to inspect its full surface.")])));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, MemoizedEvaluatorAcceptance, |ctx| {
    use crate::fresco::{Differentiate, EvalError, EvalLimits, EvalWorkspace, ExprRepos};
    use crate::silo::Arr;
    use std::sync::atomic::{AtomicBool, Ordering};

    // 1. Depth-5 diamond DAG: value 5000, each reached pure node computed at most once
    {
        let mut repos = ExprRepos::New();
        let x = repos.VarCreate("x".to_string(), true);
        let y = repos.VarCreate("y".to_string(), true);
        let x0 = repos.AddCreate(x, y);
        let x1 = repos.MultCreate(x0, x0);
        let x2 = repos.AddCreate(x1, x1);
        let x3 = repos.MultCreate(x2, x2);
        let x4 = repos.AddCreate(x3, x3);

        let bindings = [2.0f64, 3.0f64];
        let outcome =
            repos.EvaluateMemoizedWithLimits(x4, Arr::from(&bindings), &EvalLimits::default())
                 .expect("memoized diamond eval");
        jeeves_assert_eq!(ctx, outcome._Value, 5000.0);
        jeeves_assert_eq!(ctx, outcome._Memo._Computations, 7);
        jeeves_assert_eq!(ctx, outcome._Memo._MemoHits, 4);
        jeeves_assert_eq!(ctx, outcome._Memo._Requests, 11);
    }

    // 2. Repeated roots and different bindings on the same EvalWorkspace
    {
        let mut repos = ExprRepos::New();
        let x = repos.VarCreate("x".to_string(), true);
        let y = repos.VarCreate("y".to_string(), true);
        let xSq = repos.MultCreate(x, x);
        let one = repos.RealCreate(1.0);
        let t = repos.AddCreate(xSq, one);
        let rootA = repos.AddCreate(t, y);
        let rootB = repos.MultCreate(t, y);

        let mut ws = EvalWorkspace::New();
        let pass1 = ws.EvaluateManyOutcomeWithLimits(&repos,
                                                     Arr::from(&[rootA, rootB]),
                                                     Arr::from(&[3.0f64, 2.0f64]),
                                                     &EvalLimits::default())
                      ._Value
                      .expect("many roots pass 1");
        jeeves_assert_eq!(ctx, pass1[0], 12.0);
        jeeves_assert_eq!(ctx, pass1[1], 20.0);

        let pass2 = ws.EvaluateManyOutcomeWithLimits(&repos,
                                                     Arr::from(&[rootA, rootB]),
                                                     Arr::from(&[4.0f64, 5.0f64]),
                                                     &EvalLimits::default())
                      ._Value
                      .expect("many roots pass 2");
        jeeves_assert_eq!(ctx, pass2[0], 22.0);
        jeeves_assert_eq!(ctx, pass2[1], 85.0);
    }

    // 3. Two variables differentiated in the same repository and evaluated together
    {
        let mut repos = ExprRepos::New();
        let x = repos.VarCreate("x".to_string(), true);
        let y = repos.VarCreate("y".to_string(), true);
        let xSq = repos.MultCreate(x, x);
        let xy = repos.MultCreate(xSq, y);
        let dx = Differentiate(&mut repos, xy, x).expect("dx");
        let dy = Differentiate(&mut repos, xy, y).expect("dy");

        let mut ws = EvalWorkspace::New();
        let vals = ws.EvaluateManyOutcomeWithLimits(&repos,
                                                    Arr::from(&[dx, dy]),
                                                    Arr::from(&[3.0f64, 5.0f64]),
                                                    &EvalLimits::default())
                     ._Value
                     .expect("diff many");
        jeeves_assert_eq!(ctx, vals[0], 30.0);
        jeeves_assert_eq!(ctx, vals[1], 9.0);
    }

    // 4. Invalid edge and cycle detection
    {
        let mut repos = ExprRepos::New();
        let one = repos.RealCreate(1.0);
        let badAdd = repos.AddCreate(one, 9999u32);
        let err = repos.EvaluateMemoized(badAdd, Arr::Empty());
        jeeves_assert_eq!(ctx, err, Err(EvalError::InvalidNode(9999)));

        let mut cycRepos = ExprRepos::New();
        let cyc = cycRepos.AddCreate(0u32, 0u32);
        let cycErr = cycRepos.EvaluateMemoized(cyc, Arr::Empty());
        jeeves_assert_eq!(ctx, cycErr, Err(EvalError::RecursionLimitExceeded));
    }

    // 5. Deep path to an already visited node respects _MaxDepth via cached subtree depth
    {
        let mut repos = ExprRepos::New();
        let one = repos.RealCreate(1.0);
        let s1 = repos.AddCreate(one, one);
        let s2 = repos.AddCreate(s1, one);
        let d1 = repos.AddCreate(s2, one);
        let d2 = repos.AddCreate(d1, one);
        let root = repos.AddCreate(s2, d2);
        let err = repos.EvaluateMemoizedWithLimits(root,
                                                   Arr::Empty(),
                                                   &EvalLimits { _MaxDepth: 5,
                                                                 ..EvalLimits::default() });
        jeeves_assert_eq!(ctx, err, Err(EvalError::RecursionLimitExceeded));
    }

    // 6. Cancellation and unselected failing branch
    {
        let mut repos = ExprRepos::New();
        let x = repos.VarCreate("x".to_string(), true);
        let zero = repos.RealCreate(0.0);
        let one = repos.RealCreate(1.0);
        let divZero = repos.DivCreate(one, zero);
        let cond = repos.CondCreate(x, one, divZero);

        let val = repos.EvaluateMemoized(cond, Arr::from(&[1.0f64]))
                       .expect("true branch avoids div by zero");
        jeeves_assert_eq!(ctx, val, 1.0);

        let cancel = AtomicBool::new(true);
        let cancelErr = repos.EvaluateMemoizedWithLimits(cond,
                                                         Arr::from(&[1.0f64]),
                                                         &EvalLimits { _CancelFlag:
                                                                           Some(&cancel),
                                                                       ..EvalLimits::default() });
        jeeves_assert_eq!(ctx, cancelErr, Err(EvalError::Cancelled));
        cancel.store(false, Ordering::Relaxed);
        let afterCancel = repos.EvaluateMemoized(cond, Arr::from(&[1.0f64]))
                               .expect("subsequent call after cancel succeeds");
        jeeves_assert_eq!(ctx, afterCancel, 1.0);
    }
});

jeeves_test!(Fresco, StructuralInterningAndDiffPilot, |ctx| {
    use crate::flux::{FieldImp, FixedStream, IFluxExportSource};
    use crate::fresco::{
        CompileLimits, CompiledProgram, DiffLimits, DifferentiateWithLimits, ExprRepos, ExprView,
    };
    use crate::shard::{JsonGrammar, JsonParseCtx, Parser};
    use crate::silo::Arr;

    // 1. Direct constructors remain non-interning; opt-in interning shares identical structures
    {
        let mut repos = ExprRepos::New();
        let a = repos.RealCreate(2.0);
        let b = repos.RealCreate(2.0);
        jeeves_assert!(ctx, a != b);

        let ia = repos.InternRealCreate(3.0);
        let ib = repos.InternRealCreate(3.0);
        jeeves_assert_eq!(ctx, ia, ib);

        // Signed zeros and distinct NaN bit patterns remain distinguishable
        let posZero = repos.InternRealCreate(0.0);
        let negZero = repos.InternRealCreate(-0.0);
        jeeves_assert!(ctx, posZero != negZero);

        let nan1 = f64::from_bits(0x7ff8_0000_0000_0001);
        let nan2 = f64::from_bits(0x7ff8_0000_0000_0002);
        let idNan1 = repos.InternRealCreate(nan1);
        let idNan2 = repos.InternRealCreate(nan2);
        jeeves_assert!(ctx, idNan1 != idNan2);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(nan1), idNan1);

        // Distinct same-name variables remain distinguishable
        let v1 = repos.VarCreate("dup".to_string(), false);
        let v2 = repos.VarCreate("dup".to_string(), false);
        let iv1 = repos.InternVarRefCreate(repos.At::<crate::fresco::VarExpr>(v1).VarIndex())
                       .unwrap();
        let iv2 = repos.InternVarRefCreate(repos.At::<crate::fresco::VarExpr>(v2).VarIndex())
                       .unwrap();
        jeeves_assert!(ctx, iv1 != iv2);

        // Reordered subtraction / division operands remain distinct
        let x = repos.VarCreate("x".to_string(), true);
        let y = repos.VarCreate("y".to_string(), true);
        let dxy = repos.InternDiffCreate(x, y);
        let dyx = repos.InternDiffCreate(y, x);
        jeeves_assert!(ctx, dxy != dyx);
        let qxy = repos.InternDivCreate(x, y);
        let qyx = repos.InternDivCreate(y, x);
        jeeves_assert!(ctx, qxy != qyx);
    }

    // 2. Forced hash collision resolves exact structure without aliasing
    {
        let mut repos = ExprRepos::New();
        let c1 = repos.InternOrStoreWithHash(42u64, &ExprView::Real(1.0), |r| r.RealCreate(1.0));
        let c2 = repos.InternOrStoreWithHash(42u64, &ExprView::Real(2.0), |r| r.RealCreate(2.0));
        let c1Again =
            repos.InternOrStoreWithHash(42u64, &ExprView::Real(1.0), |r| r.RealCreate(1.0));
        jeeves_assert!(ctx, c1 != c2);
        jeeves_assert_eq!(ctx, c1, c1Again);
    }

    // 3. Transaction rollback after middle insertion preserves surviving entries and reuses IDs
    {
        let mut repos = ExprRepos::New();
        let keepA = repos.InternRealCreate(10.0);
        let keepB = repos.InternRealCreate(20.0);
        let sizeBefore = repos.Size();
        let idxBefore = repos.InternIndexSize();

        let txRes: Result<(), &'static str> = repos.WithTransaction(|r| {
                                                       let _mid1 = r.InternRealCreate(15.0);
                                                       let _mid2 = r.InternRealCreate(25.0);
                                                       Err("abort transaction")
                                                   });
        jeeves_assert!(ctx, txRes.is_err());
        jeeves_assert_eq!(ctx, repos.Size(), sizeBefore);
        jeeves_assert_eq!(ctx, repos.InternIndexSize(), idxBefore);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(10.0), keepA);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(20.0), keepB);

        // Retry with discarded numeric IDs reused
        let retried = repos.WithTransaction(|r| Ok::<u32, &'static str>(r.InternRealCreate(15.0)))
                           .expect("retry succeeds");
        jeeves_assert_eq!(ctx, retried, sizeBefore);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(15.0), retried);
    }

    // 4. Symbolic differentiation pilot: interning reduces nodes & compiled ops with parity
    {
        let mut repoOff = ExprRepos::New();
        let xOff = repoOff.VarCreate("x".to_string(), true);
        let eOff = repoOff.ParseExpr("sin(x^2 + 1) * cos(x^2 + 1) + exp(x^2 + 1)")
                          .unwrap();
        let dOff =
            DifferentiateWithLimits(&mut repoOff,
                                    eOff,
                                    xOff,
                                    &DiffLimits { _Intern: false,
                                                  ..DiffLimits::default() }).expect("diff off");

        let mut repoOn = ExprRepos::New();
        let xOn = repoOn.VarCreate("x".to_string(), true);
        let eOn = repoOn.ParseExpr("sin(x^2 + 1) * cos(x^2 + 1) + exp(x^2 + 1)")
                        .unwrap();
        let dOn =
            DifferentiateWithLimits(&mut repoOn,
                                    eOn,
                                    xOn,
                                    &DiffLimits { _Intern: true,
                                                  ..DiffLimits::default() }).expect("diff on");

        jeeves_assert!(ctx, repoOn.Size() <= repoOff.Size());
        let progOff = CompiledProgram::Compile(&repoOff,
                                               Arr::from(&[dOff]),
                                               &CompileLimits::default()).unwrap();
        let progOn = CompiledProgram::Compile(&repoOn,
                                              Arr::from(&[dOn]),
                                              &CompileLimits::default()).unwrap();
        jeeves_assert!(ctx, progOn.OpCount() <= progOff.OpCount());

        let valOff = repoOff.EvaluateMemoized(dOff, Arr::from(&[0.75f64]))
                            .unwrap();
        let valOn = repoOn.EvaluateMemoized(dOn, Arr::from(&[0.75f64])).unwrap();
        jeeves_assert!(ctx, (valOff - valOn).abs() < 1e-12);

        // Flux round-trip parity
        let json = format!("{}", &repoOn as &dyn IFluxExportSource);
        let mut restored = ExprRepos::New();
        {
            let mut jStream = FixedStream::from(json.as_str());
            let mut jParser = Parser::New(&mut jStream);
            let mut jCtx = JsonParseCtx::New(FieldImp::FluxSource(&mut restored));
            jeeves_assert!(ctx,
                           jParser.ParseGrammar(&JsonGrammar, &mut jCtx, 0).is_some());
        }
        let valRestored = restored.EvaluateMemoized(dOn, Arr::from(&[0.75f64]))
                                  .unwrap();
        jeeves_assert!(ctx, (valRestored - valOn).abs() < 1e-12);
    }
});

// 13. Structural Interning, Exact Key Distinctions, Forced Collisions & Transaction Rollback
jeeves_test!(Fresco, StructuralInterningAndTransactionRollback, |ctx| {
    use crate::flux::{FieldImp, FixedStream, IFluxExportSource};
    use crate::fresco::{
        CompileLimits, CompiledProgram, DiffLimits, DifferentiateWithLimits, ExprRepos, ExprView,
    };
    use crate::shard::{JsonGrammar, JsonParseCtx, Parser};
    use crate::silo::Arr;

    // 1. Exact key distinctions: same-name vars, signed zeros, distinct NaNs, operand order
    {
        let mut repos = ExprRepos::New();
        let x1 = repos.VarCreate("x".to_string(), false);
        let x2 = repos.VarCreate("x".to_string(), false);
        jeeves_assert!(ctx, x1 != x2);
        let vx1a = repos.InternVarRefCreate(0).unwrap();
        let vx1b = repos.InternVarRefCreate(0).unwrap();
        let vx2 = repos.InternVarRefCreate(1).unwrap();
        jeeves_assert_eq!(ctx, vx1a, vx1b);
        jeeves_assert!(ctx, vx1a != vx2);

        let posZero = repos.InternRealCreate(0.0);
        let negZero = repos.InternRealCreate(-0.0);
        jeeves_assert!(ctx, posZero != negZero);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(-0.0), negZero);

        let nanA = f64::from_bits(0x7ff8_0000_0000_0001);
        let nanB = f64::from_bits(0x7ff8_0000_0000_0002);
        let nA = repos.InternRealCreate(nanA);
        let nB = repos.InternRealCreate(nanB);
        jeeves_assert!(ctx, nA != nB);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(nanA), nA);

        let sub1 = repos.InternDiffCreate(vx1a, vx2).unwrap();
        let sub2 = repos.InternDiffCreate(vx2, vx1a).unwrap();
        jeeves_assert!(ctx, sub1 != sub2);
        let div1 = repos.InternDivCreate(vx1a, vx2).unwrap();
        let div2 = repos.InternDivCreate(vx2, vx1a).unwrap();
        jeeves_assert!(ctx, div1 != div2);

        // Direct constructors remain un-interned
        let d1 = repos.AddCreate(vx1a, vx2);
        let d2 = repos.AddCreate(vx1a, vx2);
        jeeves_assert!(ctx, d1 != d2);
    }

    // 2. Forced hash collision still distinguishes structurally unequal expressions
    {
        let mut repos = ExprRepos::New();
        let v1 = ExprView::Real(1.0);
        let v2 = ExprView::Real(2.0);
        let id1 = repos.InternOrStoreWithHash(0xDEAD_BEEF, &v1, |r| r.RealCreate(1.0));
        let id2 = repos.InternOrStoreWithHash(0xDEAD_BEEF, &v2, |r| r.RealCreate(2.0));
        jeeves_assert!(ctx, id1 != id2);
        let id1Again = repos.InternOrStoreWithHash(0xDEAD_BEEF, &v1, |r| r.RealCreate(1.0));
        let id2Again = repos.InternOrStoreWithHash(0xDEAD_BEEF, &v2, |r| r.RealCreate(2.0));
        jeeves_assert_eq!(ctx, id1Again, id1);
        jeeves_assert_eq!(ctx, id2Again, id2);
    }

    // 3. Transaction rollback with middle insertion, ID reuse, and retry
    {
        let mut repos = ExprRepos::New();
        let baseA = repos.InternRealCreate(10.0);
        let baseB = repos.InternRealCreate(20.0);
        let countBefore = repos.Size();
        let indexBefore = repos.InternIndexSize();

        {
            let mut tx = repos.BeginTransaction();
            let r = tx.Repos();
            let _mid = r.InternRealCreate(15.0);
            let _sum = r.InternAddCreate(baseA, baseB).unwrap();
            // Drop without commit -> rollback
        }

        jeeves_assert_eq!(ctx, repos.Size(), countBefore);
        jeeves_assert_eq!(ctx, repos.InternIndexSize(), indexBefore);
        // Surviving entries still found
        jeeves_assert_eq!(ctx, repos.InternRealCreate(10.0), baseA);
        jeeves_assert_eq!(ctx, repos.InternRealCreate(20.0), baseB);
        // Rolled-back ID is reused cleanly on retry
        let retryMid = repos.InternRealCreate(15.0);
        jeeves_assert_eq!(ctx, retryMid, countBefore);
    }

    // 4. Differentiation pilot: interning shares identical derivatives and preserves Flux & compiled parity
    {
        let mut repoOff = ExprRepos::New();
        let xOff = repoOff.VarCreate("x".to_string(), true);
        let r1Off = repoOff.ParseExpr("sin(x^2 + 1) * cos(x^2 + 1)").unwrap();
        let r2Off = repoOff.ParseExpr("sin(x^2 + 1) + exp(x^2 + 1)").unwrap();
        let d1Off = DifferentiateWithLimits(&mut repoOff,
                                            r1Off,
                                            xOff,
                                            &DiffLimits { _Intern: false,
                                                          ..DiffLimits::default() }).unwrap();
        let d2Off = DifferentiateWithLimits(&mut repoOff,
                                            r2Off,
                                            xOff,
                                            &DiffLimits { _Intern: false,
                                                          ..DiffLimits::default() }).unwrap();

        let mut repoOn = ExprRepos::New();
        let xOn = repoOn.VarCreate("x".to_string(), true);
        let r1On = repoOn.ParseExpr("sin(x^2 + 1) * cos(x^2 + 1)").unwrap();
        let r2On = repoOn.ParseExpr("sin(x^2 + 1) + exp(x^2 + 1)").unwrap();
        let d1On = DifferentiateWithLimits(&mut repoOn,
                                           r1On,
                                           xOn,
                                           &DiffLimits { _Intern: true,
                                                         ..DiffLimits::default() }).unwrap();
        let d2On = DifferentiateWithLimits(&mut repoOn,
                                           r2On,
                                           xOn,
                                           &DiffLimits { _Intern: true,
                                                         ..DiffLimits::default() }).unwrap();

        jeeves_assert!(ctx, repoOn.Size() <= repoOff.Size());

        let bindings = [0.7f64];
        let v1Off = repoOff.Evaluate(d1Off, Arr::from(&bindings)).unwrap();
        let v1On = repoOn.Evaluate(d1On, Arr::from(&bindings)).unwrap();
        let v2Off = repoOff.Evaluate(d2Off, Arr::from(&bindings)).unwrap();
        let v2On = repoOn.Evaluate(d2On, Arr::from(&bindings)).unwrap();
        jeeves_assert!(ctx, (v1Off - v1On).abs() < 1e-12);
        jeeves_assert!(ctx, (v2Off - v2On).abs() < 1e-12);

        let progOff = CompiledProgram::Compile(&repoOff,
                                               Arr::from(&[d1Off, d2Off]),
                                               &CompileLimits::default()).unwrap();
        let progOn = CompiledProgram::Compile(&repoOn,
                                              Arr::from(&[d1On, d2On]),
                                              &CompileLimits::default()).unwrap();
        jeeves_assert!(ctx, progOn.OpCount() <= progOff.OpCount());

        // Flux round-trip parity
        let fluxJson = format!("{}", &repoOn as &dyn IFluxExportSource);
        let mut restored = ExprRepos::New();
        {
            let mut stream = FixedStream::from(fluxJson.as_str());
            let mut parser = Parser::New(&mut stream);
            let mut jCtx = JsonParseCtx::New(FieldImp::FluxSource(&mut restored));
            jeeves_assert!(ctx,
                           parser.ParseGrammar(&JsonGrammar, &mut jCtx, 0).is_some());
        }
        let v1Restored = restored.Evaluate(d1On, Arr::from(&bindings)).unwrap();
        jeeves_assert!(ctx, (v1Restored - v1On).abs() < 1e-12);
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, ReachableSnapshotValidation, |ctx| {
    use crate::fresco::{CompactExprStore, ExprRepos, ReachableCompactError, VarExpr};
    use crate::silo::Arr;

    let mut repos = ExprRepos::New();
    let first = repos.VarCreate("x".into(), false);
    repos.VarCreate("x".into(), false);
    repos.VarCreate("x".into(), false);
    let shared = repos.AddCreate(first, first);
    let outer = repos.AddCreate(shared, first);
    let root = repos.AddCreate(shared, outer);
    let roots = [root];
    let snapshot = |depth| CompactExprStore::FromReachable(&repos, Arr::from(&roots), depth, 4);
    jeeves_assert_eq!(ctx,
                      snapshot(2).err(),
                      Some(ReachableCompactError::DepthExceeded(2)));
    let (store, mapped) = snapshot(3).unwrap();
    jeeves_assert_eq!(ctx, store.FindVarExact("x"), repos.FindVarExact("x"));
    jeeves_assert_eq!(ctx,
                      store.Evaluate(mapped[0], Arr::from(&[2.0])).unwrap(),
                      10.0);

    let invalid = repos.Store(Box::new(VarExpr::New(99u32)));
    let result = CompactExprStore::FromReachable(&repos, Arr::from(&[invalid]), 3, 4);
    jeeves_assert_eq!(ctx,
                      result.err(),
                      Some(ReachableCompactError::InvalidVarId(99)));
    let power = repos.PowCreate(Arr::from(&[first, first]), Arr::from(&[first]));
    let result = CompactExprStore::FromReachable(&repos, Arr::from(&[power]), 3, 4);
    jeeves_assert_eq!(ctx,
                      result.err(),
                      Some(ReachableCompactError::InvalidArity(power)));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, CompactBuiltInStorageParityAndRollback, |ctx| {
    use crate::flux::{FieldImp, FixedStream, IFluxExportSource};
    use crate::fresco::{CompactExprStore, ExprReadError, ExprRepos, ExprView};
    use crate::shard::{JsonGrammar, JsonParseCtx, Parser};
    use crate::silo::Arr;

    // 1. All 8 built-in kinds + Empty + Extension parity
    let mut repos = ExprRepos::New();
    let formula = "(a + b * c) - sin(x)^2";
    let basePart = repos.ParseExpr(formula).expect("parse formula");
    let va = repos.VarCreate("a".to_string(), true);
    let vb = repos.VarCreate("b".to_string(), true);
    let vx = repos.VarCreate("x".to_string(), true);
    let vy = repos.VarCreate("y".to_string(), true);
    let one = repos.RealCreate(1.0);
    let two = repos.RealCreate(2.0);
    let cmp = repos.LogicCreate(crate::fresco::LogicOp::Gt, va, vb);
    let notCmp = repos.LogicUnaryCreate(crate::fresco::LogicOp::Not, cmp);
    let tBranch = repos.AddCreate(vx, one);
    let fBranch = repos.DiffCreate(vy, two);
    let cond = repos.CondCreate(notCmp, tBranch, fBranch);
    let root = repos.AddCreate(basePart, cond);
    let compact = CompactExprStore::FromRepos(&repos);

    jeeves_assert_eq!(ctx, compact.Size(), repos.Size());
    jeeves_assert_eq!(ctx, compact.SzVar(), repos.SzVar());
    jeeves_assert!(ctx, compact.MemoryFootprintBytes() > 0);
    jeeves_assert!(ctx, compact.BytesPerNode() > 0.0);

    let mut id = 0u32;
    while id < repos.Size() {
        match (repos.Inspect(id), compact.Inspect(id)) {
            (Ok(ExprView::Real(a)), Ok(ExprView::Real(b))) => {
                jeeves_assert_eq!(ctx, a.to_bits(), b.to_bits());
            }
            (Ok(ExprView::Var(a)), Ok(ExprView::Var(b))) => {
                jeeves_assert_eq!(ctx, a, b);
            }
            (Ok(ExprView::Sum(pa)), Ok(ExprView::Sum(pb)))
            | (Ok(ExprView::Prod(pa)), Ok(ExprView::Prod(pb)))
            | (Ok(ExprView::Pow(pa)), Ok(ExprView::Pow(pb))) => {
                jeeves_assert_eq!(ctx, pa.CommonSize(), pb.CommonSize());
                jeeves_assert_eq!(ctx, pa.SizeChild(), pb.SizeChild());
                let mut c = 0u32;
                while c < pa.SizeChild() {
                    jeeves_assert_eq!(ctx, pa.Child(c), pb.Child(c));
                    c += 1;
                }
            }
            (Ok(ExprView::Func { name: na, arg: aa }),
             Ok(ExprView::Func { name: nb, arg: ab })) => {
                jeeves_assert_eq!(ctx, na, nb);
                jeeves_assert_eq!(ctx, aa, ab);
            }
            (Ok(ExprView::Logic { op: oa,
                                  left: la,
                                  right: ra, }),
             Ok(ExprView::Logic { op: ob,
                                  left: lb,
                                  right: rb, })) => {
                jeeves_assert_eq!(ctx, oa, ob);
                jeeves_assert_eq!(ctx, la, lb);
                jeeves_assert_eq!(ctx, ra, rb);
            }
            (Ok(ExprView::Cond { condition: ca,
                                 ifTrue: ta,
                                 ifFalse: fa, }),
             Ok(ExprView::Cond { condition: cb,
                                 ifTrue: tb,
                                 ifFalse: fb, })) => {
                jeeves_assert_eq!(ctx, ca, cb);
                jeeves_assert_eq!(ctx, ta, tb);
                jeeves_assert_eq!(ctx, fa, fb);
            }
            (Err(ea), Err(eb)) => {
                jeeves_assert_eq!(ctx, ea, eb);
            }
            _ => {
                jeeves_assert!(ctx, false);
            }
        }
        id += 1;
    }
    jeeves_assert_eq!(ctx,
                      compact.Inspect(u32::MAX).err(),
                      Some(ExprReadError::InvalidId(u32::MAX)));

    let bindings = [2.0f64, 1.0, 3.0, 0.5, 4.0];
    let valOrig = repos.Evaluate(root, Arr::from(&bindings)).unwrap();
    let valComp = compact.Evaluate(root, Arr::from(&bindings)).unwrap();
    jeeves_assert!(ctx, (valOrig - valComp).abs() < 1e-12);

    // 2. Flux export from CompactExprStore matches ExprRepos round-trip
    let compactJson = format!("{}", &compact as &dyn IFluxExportSource);
    jeeves_assert_eq!(ctx,
                      compactJson,
                      format!("{}", &repos as &dyn IFluxExportSource));
    let mut restored = ExprRepos::New();
    {
        let mut stream = FixedStream::from(compactJson.as_str());
        let mut parser = Parser::New(&mut stream);
        let mut jCtx = JsonParseCtx::New(FieldImp::FluxSource(&mut restored));
        jeeves_assert!(ctx,
                       parser.ParseGrammar(&JsonGrammar, &mut jCtx, 0).is_some());
    }
    let valRestored = restored.Evaluate(root, Arr::from(&bindings)).unwrap();
    jeeves_assert!(ctx, (valRestored - valOrig).abs() < 1e-12);

    // 3. Checkpoint / Rollback after appending children before parent publication
    let mut staged = CompactExprStore::FromRepos(&repos);
    let cp = staged.Checkpoint();
    let childrenBefore = staged.ChildPoolSize();
    let nodesBefore = staged.Size();
    let first = staged.AppendPoolChildren(Arr::from(&[0u32, 1u32])).unwrap();
    // Simulate failure before publishing parent (e.g. invalid coSize > count)
    let fail = staged.PublishSum(first, 2, 5);
    jeeves_assert!(ctx, fail.is_err());
    staged.Rollback(cp);
    jeeves_assert_eq!(ctx, staged.Size(), nodesBefore);
    jeeves_assert_eq!(ctx, staged.ChildPoolSize(), childrenBefore);

    // Retry cleanly
    let retryFirst = staged.AppendPoolChildren(Arr::from(&[0u32, 1u32])).unwrap();
    let sumId = staged.PublishSum(retryFirst, 2, 1).unwrap();
    jeeves_assert_eq!(ctx, sumId, nodesBefore);
    jeeves_assert_eq!(ctx, staged.Size(), nodesBefore + 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, OptionalDiagnosticsLimitParity, |ctx| {
    use crate::fresco::{EvalError, EvalLimits, EvalWorkspace, ExprRepos};
    use crate::silo::Arr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".to_string(), true);
    let y = repos.VarCreate("y".to_string(), true);
    let x0 = repos.AddCreate(x, y);
    let x1 = repos.MultCreate(x0, x0);
    let x2 = repos.AddCreate(x1, x1);
    let zero = repos.RealCreate(0.0);
    let one = repos.RealCreate(1.0);
    let divZero = repos.DivCreate(one, zero);
    let cond = repos.CondCreate(x, x2, divZero);

    let bindings = [2.0f64, 3.0f64];
    let bindArr = Arr::from(&bindings);
    let full = repos.EvaluateOutcomeWithLimits(cond, bindArr, &EvalLimits::default());
    let expectedVal = full._Value.expect("valid branch");
    let neededNodes = full._Counters._NodesVisited;
    let neededEdges = full._Counters._EdgesTraversed;
    let neededDepth = full._Counters._PeakDepth;
    let neededShared = full._Counters._SharedVisits;

    // 1. Limit parity just below, at, and above required work (reference evaluator)
    let valAt = repos.EvaluateValueWithLimits(cond,
                                              bindArr,
                                              &EvalLimits { _MaxNodes: neededNodes,
                                                            _MaxEdges: neededEdges,
                                                            _MaxDepth: neededDepth + 1,
                                                            _MaxSharedVisits: neededShared,
                                                            _MaxResults: 1,
                                                            ..EvalLimits::default() })
                     .expect("value at exact limits");
    jeeves_assert_eq!(ctx, valAt, expectedVal);

    let belowNodesVal = repos.EvaluateValueWithLimits(cond,
                                                      bindArr,
                                                      &EvalLimits { _MaxNodes: neededNodes - 1,
                                                                    ..EvalLimits::default() });
    let belowNodesOut = repos.EvaluateOutcomeWithLimits(cond,
                                                        bindArr,
                                                        &EvalLimits { _MaxNodes: neededNodes
                                                                                 - 1,
                                                                      ..EvalLimits::default() })
                             ._Value;
    jeeves_assert_eq!(ctx, belowNodesVal, belowNodesOut);
    jeeves_assert!(ctx,
                   matches!(belowNodesVal, Err(EvalError::NodeBudgetExceeded { .. })));

    let belowEdgesVal = repos.EvaluateValueWithLimits(cond,
                                                      bindArr,
                                                      &EvalLimits { _MaxEdges: neededEdges - 1,
                                                                    ..EvalLimits::default() });
    let belowEdgesOut = repos.EvaluateOutcomeWithLimits(cond,
                                                        bindArr,
                                                        &EvalLimits { _MaxEdges: neededEdges
                                                                                 - 1,
                                                                      ..EvalLimits::default() })
                             ._Value;
    jeeves_assert_eq!(ctx, belowEdgesVal, belowEdgesOut);
    jeeves_assert!(ctx,
                   matches!(belowEdgesVal, Err(EvalError::EdgeBudgetExceeded { .. })));

    let belowDepthVal = repos.EvaluateValueWithLimits(cond,
                                                      bindArr,
                                                      &EvalLimits { _MaxDepth: neededDepth,
                                                                    ..EvalLimits::default() });
    let belowDepthOut = repos.EvaluateOutcomeWithLimits(cond,
                                                        bindArr,
                                                        &EvalLimits { _MaxDepth: neededDepth,
                                                                      ..EvalLimits::default() })
                             ._Value;
    jeeves_assert_eq!(ctx, belowDepthVal, belowDepthOut);
    jeeves_assert_eq!(ctx, belowDepthVal, Err(EvalError::RecursionLimitExceeded));

    let belowResVal = repos.EvaluateValueWithLimits(cond,
                                                    bindArr,
                                                    &EvalLimits { _MaxResults: 0,
                                                                  ..EvalLimits::default() });
    jeeves_assert!(ctx,
                   matches!(belowResVal,
                            Err(EvalError::ResultBudgetExceeded { limit:    0,
                                                                  computed: 1, })));

    // 2. Cancellation and deadline parity
    let cancel = AtomicBool::new(true);
    let cancelVal = repos.EvaluateValueWithLimits(cond,
                                                  bindArr,
                                                  &EvalLimits { _CancelFlag: Some(&cancel),
                                                                ..EvalLimits::default() });
    jeeves_assert_eq!(ctx, cancelVal, Err(EvalError::Cancelled));
    cancel.store(false, Ordering::Relaxed);

    let expired = Instant::now() - Duration::from_secs(1);
    let deadlineVal = repos.EvaluateValueWithLimits(cond,
                                                    bindArr,
                                                    &EvalLimits { _Deadline: Some(expired),
                                                                  ..EvalLimits::default() });
    jeeves_assert_eq!(ctx, deadlineVal, Err(EvalError::DeadlineExceeded));

    // 3. Memoized workspace value-only vs outcome parity
    let mut ws = EvalWorkspace::New();
    let memoOut = ws.EvaluateOutcomeWithLimits(&repos, cond, bindArr, &EvalLimits::default());
    let memoVal = ws.EvaluateValueWithLimits(&repos, cond, bindArr, &EvalLimits::default())
                    .expect("memoized value-only");
    jeeves_assert_eq!(ctx, memoVal, memoOut._Value.expect("memoized outcome"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fresco, FolioSharesCanonicalRateCoefficients, |ctx| {
    use crate::fresco::Folio;
    use crate::silo::Buff;

    let     folio = Folio::FromJsonStr( r#"{
        "m_ParamAggr": [
            {"name":"w","expr":"w"}, {"name":"a","expr":"a"}, {"name":"b","expr":"b"}
        ],
        "m_FluxAggr": [{"name":"flux","expr":"flux{ w * x * (a + b) }"}],
        "m_SpeciesAggr": [{"name":"x","expr":"x"}, {"name":"y","expr":"y"}],
        "m_SpeciesRateAggr": [
            {"id":31,"name":"dx","expr":"dx{ flux }"},
            {"id":32,"name":"dy","expr":"(b + a) * y * w"},
            {"id":33,"name":"dz","expr":"dz"}
        ]
    }"#).unwrap();
    let     repos = folio.Repos();
    let     aggr = folio.QuasiParamAggrVarId();
    let     q = repos.SubVarLinear( aggr, 0).unwrap();
    jeeves_assert_eq!( ctx, repos.FindVarExact( "m_QuasiParam"), aggr);
    jeeves_assert_eq!( ctx, repos.VarAttrAt( aggr).Shape().Dim( 0), 1);
    jeeves_assert_eq!( ctx, folio.QuasiParamExprs().Size(), 1);
    jeeves_assert_eq!( ctx, repos.VarAttrAt( q).DepExpr(), folio.QuasiParamExprs()[0]);
    jeeves_assert_eq!( ctx, folio.SpeciesRateIds()[1], 32);
    jeeves_assert!( ctx, !repos.VarAttrAt( repos.FindVar( "dz")).HasDepExpr());

    let     dx = repos.VarAttrAt( repos.FindVar( "dx")).DepExpr();
    let     dy = folio.SpeciesRateExprs()[1];
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |_| f64::NAN);
    bindings[repos.FindVar( "w")] = 2.0;
    bindings[repos.FindVar( "a")] = 3.0;
    bindings[repos.FindVar( "b")] = 4.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    jeeves_assert_eq!( ctx, bindings[q], 14.0);
    bindings[repos.FindVar( "w")] = 5.0;
    bindings[repos.FindVar( "x")] = 3.0;
    bindings[repos.FindVar( "y")] = 4.0;
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 42.0);
    jeeves_assert_eq!( ctx, repos.Evaluate( dy, bindings.Arr()).unwrap(), 56.0);
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 105.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fresco, FolioDistributesSignedFluxTerms, |ctx| {
    use crate::fresco::Folio;
    use crate::silo::Buff;

    let     folio = Folio::FromJsonStr( r#"{
        "m_ParamAggr": [
            {"name":"w","expr":"w"}, {"name":"a","expr":"a"}, {"name":"b","expr":"b"}
        ],
        "m_SpeciesAggr": [{"name":"x","expr":"x"}, {"name":"y","expr":"y"}],
        "m_SpeciesRateAggr": [
            {"name":"dx","expr":"2 * w * (a * x - b * y)"},
            {"name":"dy","expr":"2 * b * w * y + -2 * x * w * a"}
        ]
    }"#).unwrap();
    let     repos = folio.Repos();
    jeeves_assert_eq!( ctx, folio.QuasiParamExprs().Size(), 2);
    jeeves_assert_eq!( ctx, folio.AssertionAggrVarId(), u32::MAX);
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |_| f64::NAN);
    bindings[repos.FindVar( "w")] = 2.0;
    bindings[repos.FindVar( "a")] = 3.0;
    bindings[repos.FindVar( "b")] = 5.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    bindings[repos.FindVar( "x")] = 4.0;
    bindings[repos.FindVar( "y")] = 2.0;
    jeeves_assert_eq!( ctx, repos.Evaluate( folio.SpeciesRateExprs()[0], bindings.Arr()).unwrap(), 8.0);
    jeeves_assert_eq!( ctx, repos.Evaluate( folio.SpeciesRateExprs()[1], bindings.Arr()).unwrap(), -8.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fresco, FolioKeepsSpeciesOutOfQuasiParams, |ctx| {
    use crate::fresco::Folio;
    use crate::silo::Buff;

    let     folio = Folio::FromJsonStr( r#"{
        "m_ParamAggr": [
            {"name":"v","expr":"v"}, {"name":"k","expr":"k"},
            {"name":"derived","expr":"derived{ v * x }"}
        ],
        "m_SpeciesAggr": [{"name":"x","expr":"x{ 4 }"}],
        "m_SpeciesRateAggr": [
            {"name":"dx","expr":"dx{ derived / (k + x) }"},
            {"name":"dy","expr":"(x ^ 2) ^ 2 - v / (k + 1)"}
        ]
    }"#).unwrap();
    let     repos = folio.Repos();
    let     dx = repos.VarAttrAt( repos.FindVar( "dx")).DepExpr();
    let     dy = folio.SpeciesRateExprs()[1];
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |_| f64::NAN);
    bindings[repos.FindVar( "v")] = 3.0;
    bindings[repos.FindVar( "k")] = 0.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    bindings[repos.FindVar( "x")] = 2.0;
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 3.0);
    jeeves_assert_eq!( ctx, repos.Evaluate( dy, bindings.Arr()).unwrap(), 13.0);
    bindings[repos.FindVar( "k")] = -1.0;
    jeeves_assert_eq!( ctx, folio.ComputeQuasiParams( bindings.MutArr()), Err( EvalError::DivisionByZero));
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 3.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fresco, FolioRecordsNormalizationAndDivisorAssertions, |ctx| {
    use crate::fresco::Folio;
    use crate::silo::Buff;

    let     folio = Folio::FromJsonStr( r#"{
        "m_ParamAggr": [{"name":"v","expr":"v"}, {"name":"k","expr":"k"}],
        "m_SpeciesAggr": [{"name":"x","expr":"x"}],
        "m_SpeciesRateAggr": [
            {"name":"dx","expr":"v * x / (k + x)"},
            {"name":"dy","expr":"x * v / (x + k)"}
        ]
    }"#).unwrap();
    let     repos = folio.Repos();
    let     aggr = folio.AssertionAggrVarId();
    let     assertions = folio.AssertionExprs();
    jeeves_assert_eq!( ctx, repos.FindVarExact( "m_Assertion"), aggr);
    jeeves_assert_eq!( ctx, assertions.Size(), 2);
    jeeves_assert_eq!( ctx, folio.QuasiParamExprs().Size(), 2);
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |_| f64::NAN);
    let     k = repos.FindVar( "k");
    let     x = repos.FindVar( "x");
    bindings[repos.FindVar( "v")] = 10.0;
    bindings[k] = 2.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    bindings[x] = 3.0;
    let     dx = folio.SpeciesRateExprs()[0];
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 6.0);
    jeeves_assert_eq!( ctx, repos.Evaluate( folio.SpeciesRateExprs()[1], bindings.Arr()).unwrap(), 6.0);
    let     mut scaleTests = 0;
    let     mut divisorTests = 0;
    assertions.USeg().Traverse( |i| {
        let     member = repos.SubVarLinear( aggr, i).unwrap();
        jeeves_assert_eq!( ctx, repos.VarAttrAt( member).DepExpr(), assertions[i]);
        bindings[k] = 0.0;
        let     atZero = repos.Evaluate( assertions[i], bindings.Arr()).unwrap();
        bindings[k] = -3.0;
        let     atPole = repos.Evaluate( assertions[i], bindings.Arr()).unwrap();
        scaleTests += u32::from( atZero == 0.0 && atPole == 1.0);
        divisorTests += u32::from( atZero == 1.0 && atPole == 0.0);
    });
    jeeves_assert_eq!( ctx, scaleTests, 1);
    jeeves_assert_eq!( ctx, divisorTests, 1);
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()), Err( EvalError::DivisionByZero));
    bindings[k] = 0.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 10.0);
    bindings[x] = 0.0;
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()), Err( EvalError::DivisionByZero));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fresco, FolioLoadsSavedCanonicalRates, |ctx| {
    use crate::fresco::Folio;
    use crate::silo::Buff;

    let     folio = Folio::FromJsonStr( r#"{
        "m_ParamAggr": [{"name":"k","expr":"k"}],
        "m_SpeciesAggr": [{"name":"x","expr":"x"}],
        "m_SpeciesRateAggr": [{"id":42,"name":"dx","expr":"dx{ Q.Q7 * x }"}],
        "m_QuasiParam": [{"name":"Q.Q7","expr":"Q.Q7{ 2 / k }"}],
        "m_Assertion": [{"name":"A.A4","expr":"A.A4{ k != 0 }"}]
    }"#).unwrap();
    let     repos = folio.Repos();
    let     q = repos.SubVarLinear( folio.QuasiParamAggrVarId(), 0).unwrap();
    let     a = repos.SubVarLinear( folio.AssertionAggrVarId(), 0).unwrap();
    jeeves_assert_eq!( ctx, repos.VarNameAt( q), "Q.Q7");
    jeeves_assert_eq!( ctx, repos.VarNameAt( a), "A.A4");
    jeeves_assert_eq!( ctx, folio.SpeciesRateIds()[0], 42);
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |_| f64::NAN);
    bindings[repos.FindVar( "k")] = 4.0;
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    bindings[repos.FindVar( "x")] = 6.0;
    let     dx = repos.VarAttrAt( repos.FindVar( "dx")).DepExpr();
    jeeves_assert_eq!( ctx, repos.Evaluate( dx, bindings.Arr()).unwrap(), 3.0);
    jeeves_assert_eq!( ctx, repos.Evaluate( folio.AssertionExprs()[0], bindings.Arr()).unwrap(), 1.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, FolioLoadsFaslgTcOncoV1, |ctx| {
    use crate::fresco::Folio;
    use std::path::Path;

    let path = Path::new("workdir/faslg.json");
    let folio = Folio::FromJsonFile(path).expect("faslg.json should load as Folio");
    let repos = folio.Repos();

    jeeves_assert_eq!(ctx, folio.ParamExprs().Size(), 1196);
    jeeves_assert_eq!(ctx, folio.FluxExprs().Size(), 285);
    jeeves_assert_eq!(ctx, folio.SpeciesExprs().Size(), 207);
    jeeves_assert_eq!(ctx, folio.SpeciesRateExprs().Size(), 207);
    jeeves_assert_eq!(ctx, folio.SpeciesInitValues().Size(), 207);

    // Each aggregate is itself a root aggregate Variable with Vector(N) shape.
    let checks = [(folio.ParamAggrVarId(), "m_ParamAggr", 1196u32),
                  (folio.FluxAggrVarId(), "m_FluxAggr", 285u32),
                  (folio.SpeciesAggrVarId(), "m_SpeciesAggr", 207u32),
                  (folio.SpeciesRateAggrVarId(), "m_SpeciesRateAggr", 207u32)];
    for (aggrId, expectedName, expectedLen) in checks {
        let attr = repos.VarAttrAt(aggrId);
        jeeves_assert_eq!(ctx, attr.Name(), expectedName);
        jeeves_assert!(ctx, attr.IsAggregate());
        jeeves_assert!(ctx, attr.IsRootAggregate());
        jeeves_assert_eq!(ctx, attr.Shape().Dim(0), expectedLen);
        jeeves_assert_eq!(ctx, repos.FindVarExact(expectedName), aggrId);
    }

    // Spot-check sub-variables across all 4 aggregates and their dependent expressions.
    let pVecId = repos.SubVarLinear(folio.ParamAggrVarId(), 0).unwrap();
    jeeves_assert_eq!(ctx, repos.VarNameAt(pVecId), "P.EC.VEC");
    jeeves_assert_eq!(ctx,
                      repos.VarAttrAt(pVecId).AggrIndex(),
                      folio.ParamAggrVarId());
    jeeves_assert!(ctx, repos.VarAttrAt(pVecId).HasDepExpr());

    let rAbl1Id = repos.SubVarLinear(folio.FluxAggrVarId(), 0).unwrap();
    jeeves_assert_eq!(ctx, repos.VarNameAt(rAbl1Id), "R.TC_ABL1_Actn");
    jeeves_assert_eq!(ctx,
                      repos.VarAttrAt(rAbl1Id).AggrIndex(),
                      folio.FluxAggrVarId());
    jeeves_assert!(ctx, repos.VarAttrAt(rAbl1Id).HasDepExpr());

    let sAbl1Id = repos.SubVarLinear(folio.SpeciesAggrVarId(), 2).unwrap();
    jeeves_assert_eq!(ctx, repos.VarNameAt(sAbl1Id), "S.TC_ABL1");
    jeeves_assert_eq!(ctx,
                      repos.VarAttrAt(sAbl1Id).AggrIndex(),
                      folio.SpeciesAggrVarId());
    jeeves_assert!(ctx, !repos.VarAttrAt(sAbl1Id).HasDepExpr());

    let sAbl1RateId = repos.SubVarLinear(folio.SpeciesRateAggrVarId(), 2).unwrap();
    jeeves_assert_eq!(ctx, repos.VarNameAt(sAbl1RateId), "S.TC_ABL1!");
    jeeves_assert_eq!(ctx,
                      repos.VarAttrAt(sAbl1RateId).AggrIndex(),
                      folio.SpeciesRateAggrVarId());
    jeeves_assert!(ctx, repos.VarAttrAt(sAbl1RateId).HasDepExpr());

    // Compute every coefficient with species unset. Then discard the inputs
    // and evaluate all defined rates using only species and quasi parameters.
    use crate::silo::Buff;
    jeeves_assert!( ctx, !folio.QuasiParamExprs().IsEmpty());
    jeeves_assert!( ctx, !folio.AssertionExprs().IsEmpty());
    let     mut bindings = Buff::FromDispenser( repos.SzVar(), |i| {
        if repos.VarAttrAt( i).AggrIndex() == folio.SpeciesAggrVarId()
        {
            return f64::NAN;
        }
        return 1.0;
    });
    folio.ComputeQuasiParams( bindings.MutArr()).unwrap();
    bindings.USeg().Traverse( |i| {
        let     group = repos.VarAttrAt( i).AggrIndex();
        if group == folio.SpeciesAggrVarId()
        {
            bindings[i] = 2.0;
        }
        else if group != folio.QuasiParamAggrVarId()
        {
            bindings[i] = f64::NAN;
        }
    });
    folio.SpeciesRateExprs().USeg().Traverse( |i| {
        let     rate = repos.SubVarLinear( folio.SpeciesRateAggrVarId(), i).unwrap();
        if repos.VarAttrAt( rate).HasDepExpr()
        {
            let     result = repos.Evaluate( repos.VarAttrAt( rate).DepExpr(), bindings.Arr()).unwrap();
            jeeves_assert!( ctx, result.is_finite());
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, MetronDifferenceConstraintsAndModelReplay, |ctx| {
    use crate::silo::IArr;
    use crate::fresco::{ CompactExprStore, FrescoDomain, SolveFrescoConstraints, VarDecl };
    use crate::metron::{ SatLimits, SmtResult };

    let     formulas = [
        "x - y <= 3", "3 >= x - y", "x - y < 3", "3 < x - y",
        "x - y == 3", "3 != x - y", "not (x - y <= 3)", "-3 <= x - y",
    ];
    Arr::from( &formulas).Traverse( |text| {
        let     mut repos = ExprRepos::New();
        let     root = repos.ParseExpr( text).unwrap();
        let     x = repos.FindVar( "x");
        let     y = repos.FindVar( "y");
        let     decls = [
            VarDecl { _VarId: x, _Domain: FrescoDomain::Int },
            VarDecl { _VarId: y, _Domain: FrescoDomain::Int },
        ];
        let     compact = CompactExprStore::FromRepos( &repos);
        let     readers: [&dyn crate::fresco::eval::IExprRead; 2] = [&repos, &compact];
        Arr::from( &readers).Traverse( |reader| {
            let     solution = SolveFrescoConstraints(
                *reader, Arr::from( &[root]), Arr::from( &decls), &SatLimits::default(),
            ).unwrap();
            let     bindings = [
                ( "x", solution.IntValue( x).unwrap() as f64),
                ( "y", solution.IntValue( y).unwrap() as f64),
            ];
            jeeves_assert_eq!( ctx, repos.EvaluateNamed( root, Arr::from( &bindings)).unwrap(), 1.0);
        });
        let     opposite = repos.ParseExpr( "y - x <= -4").unwrap();
        if *text == "x - y <= 3"
        {
            let     solution = SolveFrescoConstraints(
                &repos, Arr::from( &[root, opposite]), Arr::from( &decls), &SatLimits::default(),
            ).unwrap();
            jeeves_assert_eq!( ctx, solution._Result, SmtResult::Unsat);
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, MetronArithmeticGraphValidation, |ctx| {
    use crate::fresco::PrepareFrescoConstraints;

    let     mut cyclic = ExprRepos::New();
    let     cycle = cyclic.SumCreate( Arr::Empty(), Arr::from( &[0u32]));
    let     zero = cyclic.RealCreate( 0.0);
    let     root = cyclic.LogicCreate( LogicOp::Le, cycle, zero);
    let     error = PrepareFrescoConstraints( &cyclic, Arr::from( &[root]), Arr::Empty())
        .err().expect( "Arithmetic cycle must produce a diagnostic");
    jeeves_assert!( ctx, error._Message.contains( "Cycle"));

    let     mut deep = ExprRepos::New();
    let     zero = deep.RealCreate( 0.0);
    let     mut value = zero;
    USeg::FromLen( 160).Traverse( |_| {
        value = deep.SumCreate( Arr::Empty(), Arr::from( &[value]));
    });
    let     root = deep.LogicCreate( LogicOp::Le, value, zero);
    let     error = PrepareFrescoConstraints( &deep, Arr::from( &[root]), Arr::Empty())
        .err().expect( "Deep arithmetic must produce a diagnostic");
    jeeves_assert!( ctx, error._Message.contains( "depth"));

    let     mut boolean = deep.RealCreate( 1.0);
    USeg::FromLen( 160).Traverse( |_| {
        boolean = deep.LogicUnaryCreate( LogicOp::Not, boolean);
    });
    let     error = PrepareFrescoConstraints( &deep, Arr::from( &[boolean]), Arr::Empty())
        .err().expect( "Deep Boolean expressions must produce a diagnostic");
    jeeves_assert!( ctx, error._Message.contains( "depth"));

    let     mut shared = ExprRepos::New();
    let     mut value = shared.RealCreate( 1.0);
    USeg::FromLen( 40).Traverse( |_| {
        value = shared.AddCreate( value, value);
    });
    let     expected = shared.RealCreate( 1_099_511_627_776.0);
    let     root = shared.LogicCreate( LogicOp::Eq, value, expected);
    let     prepared = PrepareFrescoConstraints( &shared, Arr::from( &[root]), Arr::Empty()).unwrap();
    jeeves_assert!( ctx, matches!( prepared.Solve( &crate::metron::SatLimits::default())._Result,
                                crate::metron::SmtResult::Sat( _)));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, MetronBooleanAndIntegerConstraints, |ctx| {
    use crate::fresco::{
        CompactExprStore, FrescoDomain, PrepareFrescoConstraints, SolveFrescoConstraints, VarDecl,
    };
    use crate::metron::{SatLimits, SmtResult};

    let     limits = SatLimits::default();

    // 1. Boolean: (a or b) and not a -> a = false, b = true
    let     mut repos = ExprRepos::New();
    let     e = repos.ParseExpr("(a or b) and not a").unwrap();
    let     aId = repos.FindVar("a");
    let     bId = repos.FindVar("b");
    let     decls = [
        VarDecl { _VarId: aId, _Domain: FrescoDomain::Bool },
        VarDecl { _VarId: bId, _Domain: FrescoDomain::Bool },
    ];
    let     sol = SolveFrescoConstraints(&repos, Arr::from(&[e]), Arr::from(&decls), &limits).unwrap();
    jeeves_assert_eq!(ctx, sol.BoolValue(aId), Some(false));
    jeeves_assert_eq!(ctx, sol.BoolValue(bId), Some(true));

    // Also via CompactExprStore (second IExprRead implementation)
    let     compact = CompactExprStore::FromRepos(&repos);
    let     solCompact = SolveFrescoConstraints(&compact, Arr::from(&[e]), Arr::from(&decls), &limits).unwrap();
    jeeves_assert_eq!(ctx, solCompact.BoolValue(aId), Some(false));
    jeeves_assert_eq!(ctx, solCompact.BoolValue(bId), Some(true));

    // 2. Two individually satisfiable roots that contradict together
    let     notB = repos.ParseExpr("not b").unwrap();
    let     unsatSol = SolveFrescoConstraints(&repos, Arr::from(&[e, notB]), Arr::from(&decls), &limits).unwrap();
    jeeves_assert!(ctx, matches!(unsatSol._Result, SmtResult::Unsat));

    // 3. Same-name distinct-ID variables stay distinct
    let     mut dupRepos = ExprRepos::New();
    let     v1 = dupRepos.VarCreate("x".into(), false);
    let     v2 = dupRepos.VarCreate("x".into(), false);
    let     v1Id = dupRepos.TryAt::<VarExpr>(v1).unwrap().VarIndex();
    let     v2Id = dupRepos.TryAt::<VarExpr>(v2).unwrap().VarIndex();
    let     notV2 = dupRepos.LogicUnaryCreate(LogicOp::Not, v2);
    let     both = dupRepos.LogicCreate(LogicOp::And, v1, notV2);
    let     dupDecls = [
        VarDecl { _VarId: v1Id, _Domain: FrescoDomain::Bool },
        VarDecl { _VarId: v2Id, _Domain: FrescoDomain::Bool },
    ];
    let     dupSol = SolveFrescoConstraints(&dupRepos, Arr::from(&[both]), Arr::from(&dupDecls), &limits).unwrap();
    jeeves_assert_eq!(ctx, dupSol.BoolValue(v1Id), Some(true));
    jeeves_assert_eq!(ctx, dupSol.BoolValue(v2Id), Some(false));

    // 4. Integer SMT opening formula: ((x >= 8) or (x <= 2)) and (x <= 5) -> x <= 2
    let     mut intRepos = ExprRepos::New();
    let     fOpen = intRepos.ParseExpr("((x >= 8) or (x <= 2)) and (x <= 5)").unwrap();
    let     xId = intRepos.FindVar("x");
    let     intDecls = [VarDecl { _VarId: xId, _Domain: FrescoDomain::Int }];
    let     intSol = SolveFrescoConstraints(&intRepos, Arr::from(&[fOpen]), Arr::from(&intDecls), &limits).unwrap();
    let     xVal = intSol.IntValue(xId).expect("x integer model");
    jeeves_assert!(ctx, xVal <= 2);

    // 5. Adding (x >= 3) -> Unsat
    let     ge3 = intRepos.ParseExpr("x >= 3").unwrap();
    let     intUnsat = SolveFrescoConstraints(&intRepos, Arr::from(&[fOpen, ge3]), Arr::from(&intDecls), &limits).unwrap();
    jeeves_assert!(ctx, matches!(intUnsat._Result, SmtResult::Unsat));

    // 6. Negative-polarity integer comparison: not (x <= 5) -> x >= 6, and not (x <= 5) and (x <= 5) -> Unsat
    let     notLe5 = intRepos.ParseExpr("not (x <= 5)").unwrap();
    let     le5 = intRepos.ParseExpr("x <= 5").unwrap();
    let     negSol = SolveFrescoConstraints(&intRepos, Arr::from(&[notLe5]), Arr::from(&intDecls), &limits).unwrap();
    jeeves_assert!(ctx, negSol.IntValue(xId).unwrap() >= 6);
    let     negUnsat = SolveFrescoConstraints(&intRepos, Arr::from(&[notLe5, le5]), Arr::from(&intDecls), &limits).unwrap();
    jeeves_assert!(ctx, matches!(negUnsat._Result, SmtResult::Unsat));

    // 7. Difference constraint negative cycle: x - y <= 3 and y - x <= -4 -> Unsat
    let     diff1 = intRepos.ParseExpr("x - y <= 3").unwrap();
    let     diff2 = intRepos.ParseExpr("y - x <= -4").unwrap();
    let     yId = intRepos.FindVar("y");
    let     xyDecls = [
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Int },
        VarDecl { _VarId: yId, _Domain: FrescoDomain::Int },
    ];
    let     diffUnsat = SolveFrescoConstraints(&intRepos, Arr::from(&[diff1, diff2]), Arr::from(&xyDecls), &limits).unwrap();
    jeeves_assert!(ctx, matches!(diffUnsat._Result, SmtResult::Unsat));

    // 8. Unsupported general linear inequality (2*x + y <= 7) yields diagnostic with expression ID
    let     bad = intRepos.ParseExpr("2*x + y <= 7").unwrap();
    let     diag = PrepareFrescoConstraints(&intRepos, Arr::from(&[bad]), Arr::from(&xyDecls))
        .err()
        .expect("2*x + y <= 7 must produce a preparation diagnostic");
    jeeves_assert!(ctx, diag._ExprId != u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fresco, MetronExhaustiveMixedAndSessionRetry, |ctx| {
    use crate::fresco::{
        CompactExprStore, FrescoDomain, PrepareFrescoConstraints, SolveFrescoConstraints, VarDecl,
    };
    use crate::metron::{SatLimits, SmtResult, UnknownReason};

    // 1. Mixed formula exhaustive enumeration on x, y in [-2, 2] and b in {false, true} (50 assignments)
    let     mut repos = ExprRepos::New();
    let     formula = repos.ParseExpr("((x - y <= 1) and (b or (y <= 0))) and (not b or (x >= 1))").unwrap();
    let     xId = repos.FindVar("x");
    let     yId = repos.FindVar("y");
    let     bId = repos.FindVar("b");
    let     decls = [
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Int },
        VarDecl { _VarId: yId, _Domain: FrescoDomain::Int },
        VarDecl { _VarId: bId, _Domain: FrescoDomain::Bool },
    ];

    let     compact = CompactExprStore::FromRepos(&repos);
    let     solLive = SolveFrescoConstraints(&repos, Arr::from(&[formula]), Arr::from(&decls), &SatLimits::default()).unwrap();
    let     solCompact = SolveFrescoConstraints(&compact, Arr::from(&[formula]), Arr::from(&decls), &SatLimits::default()).unwrap();

    let     checkMixed = |xv: i128, yv: i128, bv: bool| -> bool {
        (xv - yv <= 1) && (bv || yv <= 0) && (!bv || xv >= 1)
    };
    let     lx = solLive.IntValue(xId).unwrap();
    let     ly = solLive.IntValue(yId).unwrap();
    let     lb = solLive.BoolValue(bId).unwrap();
    jeeves_assert!(ctx, checkMixed(lx, ly, lb));
    let     cx = solCompact.IntValue(xId).unwrap();
    let     cy = solCompact.IntValue(yId).unwrap();
    let     cb = solCompact.BoolValue(bId).unwrap();
    jeeves_assert!(ctx, checkMixed(cx, cy, cb));

    // Enumerate all 5 * 5 * 2 = 50 bounded assignments and confirm at least one satisfies formula
    let     mut feasible = 0u32;
    USeg::FromLen(5).Traverse(|xi| {
        let     xv = (xi as i128) - 2;
        USeg::FromLen(5).Traverse(|yi| {
            let     yv = (yi as i128) - 2;
            if checkMixed(xv, yv, false) { feasible += 1; }
            if checkMixed(xv, yv, true) { feasible += 1; }
        });
    });
    jeeves_assert!(ctx, feasible > 0);

    // 2. Large exact integer replay (2^53 - 1)
    let     mut bigRepos = ExprRepos::New();
    let     bigExpr = bigRepos.ParseExpr("x >= 9007199254740991").unwrap();
    let     bigX = bigRepos.FindVar("x");
    let     bigDecls = [VarDecl { _VarId: bigX, _Domain: FrescoDomain::Int }];
    let     bigSol = SolveFrescoConstraints(&bigRepos, Arr::from(&[bigExpr]), Arr::from(&bigDecls), &SatLimits::default()).unwrap();
    jeeves_assert!(ctx, bigSol.IntValue(bigX).unwrap() >= 9_007_199_254_740_991);

    // 3. Depth boundary: A = 80 negations of 0, B = 80 negations around A -> both [A, B] and [B, A] exceed 128
    let     mut deepRepos = ExprRepos::New();
    let     mut cur = deepRepos.RealCreate(0.0);
    USeg::FromLen(80).Traverse(|_| { cur = deepRepos.LogicUnaryCreate(LogicOp::Not, cur); });
    let     nodeA = cur;
    USeg::FromLen(80).Traverse(|_| { cur = deepRepos.LogicUnaryCreate(LogicOp::Not, cur); });
    let     nodeB = cur;
    jeeves_assert!(ctx, PrepareFrescoConstraints(&deepRepos, Arr::from(&[nodeA, nodeB]), Arr::Empty()).is_err());
    jeeves_assert!(ctx, PrepareFrescoConstraints(&deepRepos, Arr::from(&[nodeB, nodeA]), Arr::Empty()).is_err());

    // 4. Conflicting domain declarations fail in either order
    let     conflict1 = [
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Bool },
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Int },
    ];
    let     conflict2 = [
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Int },
        VarDecl { _VarId: xId, _Domain: FrescoDomain::Bool },
    ];
    jeeves_assert!(ctx, PrepareFrescoConstraints(&repos, Arr::from(&[formula]), Arr::from(&conflict1)).is_err());
    jeeves_assert!(ctx, PrepareFrescoConstraints(&repos, Arr::from(&[formula]), Arr::from(&conflict2)).is_err());

    // 5. Reusable FrescoConstraintSession retries after interruption without re-reading graph
    let     prepared = PrepareFrescoConstraints(&repos, Arr::from(&[formula]), Arr::from(&decls)).unwrap();
    let     mut session = prepared.IntoSession();
    let     tight = SatLimits { _MaxDecisions: 0, ..SatLimits::default() };
    let     interrupted = session.Solve(&tight);
    jeeves_assert!(ctx, matches!(interrupted._Result, SmtResult::Unknown { _Reason: UnknownReason::DecisionBudgetExceeded, .. }));
    let     retried = session.Solve(&SatLimits::default());
    let     rx = retried.IntValue(xId).unwrap();
    let     ry = retried.IntValue(yId).unwrap();
    let     rb = retried.BoolValue(bId).unwrap();
    jeeves_assert!(ctx, checkMixed(rx, ry, rb));
});

//-------------------------------------------------------------------------------------------------
