// _tests.rs --------------------------------------------------------------------------------------
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };
use crate::metron::{
    ArithResult, ArithWorkspace, DiffConstraint, K_ZERO_INT_VAR, Lit, SatLimits, SatPrepError,
    SatProblem, SatResult, SatVar, SatWorkspace, SmtProblem, SmtResult, SmtWorkspace,
    UnknownReason,
};
use crate::silo::{ Arr, IArr, USeg };
use core::sync::atomic::AtomicBool;

// Metron component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SatCoreBasicAndEdgeCases, |ctx| {
    let     mut ws = SatWorkspace::New();
    let     limits = SatLimits::default();

    // 1. Empty formula is Sat
    let     empty = SatProblem::New();
    match ws.Solve( &empty, &limits)
    {
        SatResult::Sat( model) => jeeves_assert_eq!( ctx, model.Size(), 0),
        other => panic!( "Expected Sat for empty formula, got {:?}", other),
    }

    // 2. Empty clause is Unsat
    let     mut hasEmpty = SatProblem::WithVars( 1).unwrap();
    hasEmpty.AddClause( Arr::Empty()).unwrap();
    jeeves_assert!( ctx, hasEmpty.HasEmptyClause());
    jeeves_assert_eq!( ctx, ws.Solve( &hasEmpty, &limits), SatResult::Unsat);

    // 3. Unit & two-literal clauses: (a or b) and (not a) -> a = false, b = true
    let     mut p = SatProblem::New();
    let     a = p.NewVar().unwrap();
    let     b = p.NewVar().unwrap();
    let     c = p.NewVar().unwrap(); // spare variable
    p.AddClause( Arr::from( &[Lit::Pos( a), Lit::Pos( b)])).unwrap();
    p.AddClause( Arr::from( &[Lit::Neg( a)])).unwrap();
    match ws.Solve( &p, &limits)
    {
        SatResult::Sat( model) =>
        {
            jeeves_assert!( ctx, p.VerifyModel( model.Arr()));
            jeeves_assert!( ctx, !model[a.Index()]);
            jeeves_assert!( ctx, model[b.Index()]);
            jeeves_assert_eq!( ctx, model.Size(), 3);
            let     _ = c;
        }
        other => panic!( "Expected Sat, got {:?}", other),
    }

    // 4. Append-then-re-solve: adding (not b) makes it Unsat
    p.AddClause( Arr::from( &[Lit::Neg( b)])).unwrap();
    jeeves_assert_eq!( ctx, ws.Solve( &p, &limits), SatResult::Unsat);

    // 5. Duplicate literals & tautologies
    let     mut taut = SatProblem::WithVars( 2).unwrap();
    let     v0 = SatVar( 0);
    let     v1 = SatVar( 1);
    taut.AddClause( Arr::from( &[Lit::Pos( v0), Lit::Neg( v0), Lit::Pos( v1)])).unwrap();
    jeeves_assert_eq!( ctx, taut.ClauseCount(), 0); // tautology omitted
    taut.AddClause( Arr::from( &[Lit::Pos( v1), Lit::Pos( v1)])).unwrap();
    jeeves_assert_eq!( ctx, taut.ClauseCount(), 1);
    jeeves_assert_eq!( ctx, taut.LiteralCount(), 1);
    match ws.Solve( &taut, &limits)
    {
        SatResult::Sat( model) =>
        {
            jeeves_assert!( ctx, taut.VerifyModel( model.Arr()));
            jeeves_assert!( ctx, model[v1.Index()]);
        }
        other => panic!( "Expected Sat, got {:?}", other),
    }

    // 6. Invalid variable ID leaves problem intact
    let     prevClauses = taut.ClauseCount();
    let     prevLits = taut.LiteralCount();
    let     err = taut.AddClause( Arr::from( &[Lit::Pos( v0), Lit::Pos( SatVar( 99))]));
    jeeves_assert_eq!( ctx, err, Err( SatPrepError::InvalidVar { var: 99, num_vars: 2 }));
    jeeves_assert_eq!( ctx, taut.ClauseCount(), prevClauses);
    jeeves_assert_eq!( ctx, taut.LiteralCount(), prevLits);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SatBacktrackBudgetAndRetry, |ctx| {
    // Branching formula requiring backtracking:
    // (!a or c) & (!a or !c) & (a or b) & (b or c)
    // First branch a=true propagates c=true and conflicts on (!a or !c);
    // backtracking flips a=false and propagates b=true from (a or b).
    let     mut p = SatProblem::WithVars( 3).unwrap();
    let     a = SatVar( 0);
    let     b = SatVar( 1);
    let     c = SatVar( 2);
    p.AddClause( Arr::from( &[Lit::Neg( a), Lit::Pos( c)])).unwrap();
    p.AddClause( Arr::from( &[Lit::Neg( a), Lit::Neg( c)])).unwrap();
    p.AddClause( Arr::from( &[Lit::Pos( a), Lit::Pos( b)])).unwrap();
    p.AddClause( Arr::from( &[Lit::Pos( b), Lit::Pos( c)])).unwrap();

    let     mut ws = SatWorkspace::New();

    // Decision budget 0 -> Unknown, then retry with full budget -> Sat
    let     tight = SatLimits { _MaxDecisions: 0, ..SatLimits::default() };
    match ws.Solve( &p, &tight)
    {
        SatResult::Unknown { _Reason, .. } =>
            jeeves_assert_eq!( ctx, _Reason, UnknownReason::DecisionBudgetExceeded),
        other => panic!( "Expected Unknown(DecisionBudgetExceeded), got {:?}", other),
    }

    // Cancellation -> Unknown, then retry -> Sat
    let     cancel = AtomicBool::new( true);
    let     cancelLimits = SatLimits { _Cancel: Some( &cancel), ..SatLimits::default() };
    match ws.Solve( &p, &cancelLimits)
    {
        SatResult::Unknown { _Reason, .. } =>
            jeeves_assert_eq!( ctx, _Reason, UnknownReason::Cancelled),
        other => panic!( "Expected Unknown(Cancelled), got {:?}", other),
    }

    match ws.Solve( &p, &SatLimits::default())
    {
        SatResult::Sat( model) =>
        {
            jeeves_assert!( ctx, p.VerifyModel( model.Arr()));
            jeeves_assert!( ctx, !model[0]);
            jeeves_assert!( ctx, model[1]);
        }
        other => panic!( "Expected Sat on retry, got {:?}", other),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SatExhaustiveOracleParity, |ctx| {
    let     mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let     mut nextU32 = |bound: u32| -> u32 {
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        return ( ( rng.wrapping_mul( 0x2545_F491_4F6C_DD1Du64) >> 32) as u32) % bound;
    };

    let     mut satCount = 0u32;
    let     mut unsatCount = 0u32;
    let     mut ws = SatWorkspace::New();
    let     limits = SatLimits::default();

    USeg::FromLen( 40).Traverse( |_| {
        let     numVars = 4u32;
        let     numClauses = 6 + nextU32( 10);
        let     mut p = SatProblem::WithVars( numVars).unwrap();
        USeg::FromLen( numClauses).Traverse( |_| {
            let     l0 = Lit::FromVar( SatVar( nextU32( numVars)), nextU32( 2) == 1);
            let     l1 = Lit::FromVar( SatVar( nextU32( numVars)), nextU32( 2) == 1);
            let     l2 = Lit::FromVar( SatVar( nextU32( numVars)), nextU32( 2) == 1);
            p.AddClause( Arr::from( &[l0, l1, l2])).unwrap();
        });

        // Exhaustive truth-table oracle over 2^4 = 16 assignments
        let     mut oracleSat = false;
        let     mut assign = [false; 4];
        USeg::FromLen( 16).Traverse( |mask| {
            USeg::FromLen( 4).Traverse( |bit| {
                assign[bit as usize] = ( ( mask >> bit) & 1) != 0;
            });
            if p.VerifyModel( Arr::from( &assign))
            {
                oracleSat = true;
            }
        });

        match ws.Solve( &p, &limits)
        {
            SatResult::Sat( model) =>
            {
                jeeves_assert!( ctx, oracleSat);
                jeeves_assert!( ctx, p.VerifyModel( model.Arr()));
                satCount += 1;
            }
            SatResult::Unsat =>
            {
                jeeves_assert!( ctx, !oracleSat);
                unsatCount += 1;
            }
            other => panic!( "Unexpected Unknown in small oracle test: {:?}", other),
        }
    });

    jeeves_assert!( ctx, satCount > 0 && unsatCount > 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, ArithDifferenceLogicAndConflicts, |ctx| {
    let     mut arith = ArithWorkspace::New();

    // 1. Negative cycle: x - y <= 3 and y - x <= -4 -> 0 <= -1 contradiction
    let     c0 = DiffConstraint { _X: 0, _Y: 1, _Bound: 3, _Lit: Lit::Pos( SatVar( 0)) };
    let     c1 = DiffConstraint { _X: 1, _Y: 0, _Bound: -4, _Lit: Lit::Pos( SatVar( 1)) };
    let     res = arith.Check( 2, Arr::from( &[c0, c1]), Arr::from( &[true, true]));
    match res
    {
        ArithResult::Conflict( lits) =>
        {
            jeeves_assert_eq!( ctx, lits.Size(), 2);
            jeeves_assert!( ctx, lits[0] == Lit::Pos( SatVar( 0)) || lits[1] == Lit::Pos( SatVar( 0)));
            jeeves_assert!( ctx, lits[0] == Lit::Pos( SatVar( 1)) || lits[1] == Lit::Pos( SatVar( 1)));
        }
        other => panic!( "Expected Conflict, got {:?}", other),
    }

    // 2. False polarity: !(x <= 5)  <=>  -x <= -6  <=>  x >= 6
    let     cx = DiffConstraint { _X: 0, _Y: K_ZERO_INT_VAR, _Bound: 5, _Lit: Lit::Pos( SatVar( 0)) };
    match arith.Check( 1, Arr::from( &[cx]), Arr::from( &[false]))
    {
        ArithResult::Sat( vals) => jeeves_assert!( ctx, vals[0] >= 6),
        other => panic!( "Expected Sat with x >= 6, got {:?}", other),
    }

    // 3. Disconnected variables: x <= -2 and y >= 4
    let     dx = DiffConstraint { _X: 0, _Y: K_ZERO_INT_VAR, _Bound: -2, _Lit: Lit::Pos( SatVar( 0)) };
    let     dy = DiffConstraint { _X: K_ZERO_INT_VAR, _Y: 1, _Bound: -4, _Lit: Lit::Pos( SatVar( 1)) };
    match arith.Check( 2, Arr::from( &[dx, dy]), Arr::from( &[true, true]))
    {
        ArithResult::Sat( vals) =>
        {
            jeeves_assert!( ctx, vals[0] <= -2);
            jeeves_assert!( ctx, vals[1] >= 4);
        }
        other => panic!( "Expected Sat, got {:?}", other),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SmtRequestBudgetsAndRetry, |ctx| {
    let     limits = [
        SatLimits { _MaxDecisions: 2, ..SatLimits::default() },
        SatLimits { _MaxPropagations: 3, ..SatLimits::default() },
    ];
    Arr::from( &limits).Traverse( |limit| {
        let     mut problem = SmtProblem::New();
        let     x = problem.NewIntVar();
        let     ge8 = problem.NewBoolVar().unwrap();
        let     le2 = problem.NewBoolVar().unwrap();
        let     le5 = problem.NewBoolVar().unwrap();
        problem.AddDiffConstraint( K_ZERO_INT_VAR, x, -8, Lit::Pos( ge8)).unwrap();
        problem.AddDiffConstraint( x, K_ZERO_INT_VAR, 2, Lit::Pos( le2)).unwrap();
        problem.AddDiffConstraint( x, K_ZERO_INT_VAR, 5, Lit::Pos( le5)).unwrap();
        problem.AddClause( Arr::from( &[Lit::Pos( ge8), Lit::Pos( le2)])).unwrap();
        problem.AddClause( Arr::from( &[Lit::Pos( le5)])).unwrap();
        let     mut workspace = SmtWorkspace::New();
        match workspace.Solve( &mut problem, limit)
        {
            SmtResult::Unknown { _Reason, _Stats, _TheoryChecks } =>
            {
                let     expected = if limit._MaxDecisions == 2
                {
                    UnknownReason::DecisionBudgetExceeded
                }
                else
                {
                    UnknownReason::PropagationBudgetExceeded
                };
                jeeves_assert_eq!( ctx, _Reason, expected);
                jeeves_assert!( ctx, _Stats._Decisions <= limit._MaxDecisions);
                jeeves_assert!( ctx, _Stats._Propagations <= limit._MaxPropagations);
                jeeves_assert!( ctx, _TheoryChecks >= 1);
            }
            other => panic!( "Expected request budget exhaustion, got {:?}", other),
        }
        match workspace.Solve( &mut problem, &SatLimits::default())
        {
            SmtResult::Sat( model) => jeeves_assert!( ctx, model._Ints[x] <= 2),
            other => panic!( "Expected successful retry, got {:?}", other),
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, ArithInterruptionAndSmtDeadline, |ctx| {
    use std::sync::atomic::Ordering;
    use std::time::{ Duration, Instant };

    let     mut constraints = crate::silo::Stash::New();
    USeg::FromLen( 10_000).Traverse( |i| {
        constraints.Push( DiffConstraint {
            _X: i, _Y: i + 1, _Bound: -1, _Lit: Lit::Pos( SatVar( 0)),
        });
    });
    let     mut workspace = ArithWorkspace::New();
    let     cancelled = AtomicBool::new( false);
    std::thread::scope( |scope| {
        scope.spawn( || {
            std::thread::sleep( Duration::from_millis( 10));
            cancelled.store( true, Ordering::Relaxed);
        });
        let     limits = SatLimits { _Cancel: Some( &cancelled), ..SatLimits::default() };
        jeeves_assert_eq!( ctx,
            workspace.CheckWithLimits( 10_001, constraints.Arr(), Arr::from( &[true]), &limits),
            ArithResult::Unknown( UnknownReason::Cancelled));
    });

    let     small = DiffConstraint {
        _X: 0, _Y: K_ZERO_INT_VAR, _Bound: -2, _Lit: Lit::Pos( SatVar( 0)),
    };
    jeeves_assert!( ctx, matches!( workspace.Check( 1, Arr::from( &[small]), Arr::from( &[true])),
                                 ArithResult::Sat( _)));

    let     mut problem = SmtProblem::New();
    USeg::FromLen( 10_001).Traverse( |_| { problem.NewIntVar(); });
    let     guard = problem.NewBoolVar().unwrap();
    constraints.Arr().Traverse( |edge| {
        problem.AddDiffConstraint( edge._X, edge._Y, edge._Bound, Lit::Pos( guard)).unwrap();
    });
    problem.AddClause( Arr::from( &[Lit::Pos( guard)])).unwrap();
    let     clauses = problem.SatProblem().ClauseCount();
    let     limits = SatLimits {
        _Deadline: Some( Instant::now() + Duration::from_millis( 10)),
        ..SatLimits::default()
    };
    let     mut smtWorkspace = SmtWorkspace::New();
    match smtWorkspace.Solve( &mut problem, &limits)
    {
        SmtResult::Unknown { _Reason, .. } =>
            jeeves_assert_eq!( ctx, _Reason, UnknownReason::DeadlineExceeded),
        other => panic!( "Expected arithmetic deadline interruption, got {:?}", other),
    }
    jeeves_assert_eq!( ctx, problem.SatProblem().ClauseCount(), clauses);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SmtFeedbackLoopAndConflictLearning, |ctx| {
    // Opening formula: ((x >= 8) or (x <= 2)) and (x <= 5)
    // Make SAT pick x >= 8 first (Lit::Pos(v_ge8) is tried first by DPLL).
    let     mut prob = SmtProblem::New();
    let     x = prob.NewIntVar();
    let     vGe8 = prob.NewBoolVar().unwrap(); // x >= 8  <=>  0 - x <= -8
    let     vLe2 = prob.NewBoolVar().unwrap(); // x <= 2  <=>  x - 0 <= 2
    let     vLe5 = prob.NewBoolVar().unwrap(); // x <= 5  <=>  x - 0 <= 5

    prob.AddDiffConstraint( K_ZERO_INT_VAR, x, -8, Lit::Pos( vGe8)).unwrap();
    prob.AddDiffConstraint( x, K_ZERO_INT_VAR, 2, Lit::Pos( vLe2)).unwrap();
    prob.AddDiffConstraint( x, K_ZERO_INT_VAR, 5, Lit::Pos( vLe5)).unwrap();

    prob.AddClause( Arr::from( &[Lit::Pos( vGe8), Lit::Pos( vLe2)])).unwrap();
    prob.AddClause( Arr::from( &[Lit::Pos( vLe5)])).unwrap();

    let     mut ws = SmtWorkspace::New();
    match ws.Solve( &mut prob, &SatLimits::default())
    {
        SmtResult::Sat( model) =>
        {
            jeeves_assert!( ctx, model._Ints[x] <= 2);
            jeeves_assert!( ctx, ws.LastTheoryChecks() >= 2);
        }
        other => panic!( "Expected Sat with x <= 2, got {:?}", other),
    }

    // Adding x >= 3 makes both branches Unsat
    let     vGe3 = prob.NewBoolVar().unwrap();
    prob.AddDiffConstraint( K_ZERO_INT_VAR, x, -3, Lit::Pos( vGe3)).unwrap();
    prob.AddClause( Arr::from( &[Lit::Pos( vGe3)])).unwrap();
    jeeves_assert_eq!( ctx, ws.Solve( &mut prob, &SatLimits::default()), SmtResult::Unsat);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SatRawClauseEvaluationAndSentinelIds, |ctx| {
    // 1. Sentinel & high unrepresentable variable IDs on both Pos/Neg/FromVar
    let     mut p = SatProblem::WithVars( 1).unwrap();
    let     v0 = SatVar( 0);
    p.AddClause( Arr::from( &[Lit::Pos( v0)])).unwrap();
    let     clausesBefore = p.ClauseCount();
    let     litsBefore = p.LiteralCount();

    let     badVars = [SatVar( 0x8000_0000), SatVar::Invalid()];
    for bad in badVars
    {
        jeeves_assert!( ctx, p.AddClause( Arr::from( &[Lit::Pos( bad)])).is_err());
        jeeves_assert!( ctx, p.AddClause( Arr::from( &[Lit::Neg( bad)])).is_err());
        jeeves_assert!( ctx, p.AddClause( Arr::from( &[Lit::FromVar( bad, true)])).is_err());
        jeeves_assert_eq!( ctx, p.ClauseCount(), clausesBefore);
        jeeves_assert_eq!( ctx, p.LiteralCount(), litsBefore);
    }

    // 2. Evaluate raw un-normalized clauses (duplicates, tautologies) independently of VerifyModel
    let     evalRaw = |rawClauses: &[&[Lit]], assign: &[bool; 4]| -> bool {
        let     mut cIdx = 0usize;
        while cIdx < rawClauses.len()
        {
            let     clause = rawClauses[cIdx];
            let     mut sat = false;
            let     mut k = 0usize;
            while k < clause.len()
            {
                let     lit = clause[k];
                let     v = assign[lit.Var().Index() as usize];
                if ( !lit.IsNeg() && v) || ( lit.IsNeg() && !v)
                {
                    sat = true;
                    break;
                }
                k += 1;
            }
            if !sat { return false; }
            cIdx += 1;
        }
        return true;
    };

    let     a = SatVar( 0);
    let     b = SatVar( 1);
    let     c = SatVar( 2);
    let     d = SatVar( 3);
    let     raw0 = [Lit::Pos( a), Lit::Pos( a), Lit::Neg( b)];
    let     raw1 = [Lit::Pos( c), Lit::Neg( c), Lit::Pos( d)];
    let     raw2 = [Lit::Neg( a), Lit::Pos( d)];
    let     rawClauses: [&[Lit]; 3] = [&raw0, &raw1, &raw2];

    let     mut pRaw = SatProblem::WithVars( 4).unwrap();
    pRaw.AddClause( Arr::from( &raw0)).unwrap();
    pRaw.AddClause( Arr::from( &raw1)).unwrap();
    pRaw.AddClause( Arr::from( &raw2)).unwrap();

    let     mut ws = SatWorkspace::New();
    match ws.Solve( &pRaw, &SatLimits::default())
    {
        SatResult::Sat( model) =>
        {
            let     assign = [model[0], model[1], model[2], model[3]];
            jeeves_assert!( ctx, evalRaw( &rawClauses, &assign));
        }
        other => panic!( "Expected Sat, got {:?}", other),
    }

    // Adding an empty clause makes it Unsat, matching raw evaluation
    let     rawEmpty: [&[Lit]; 4] = [&raw0, &raw1, &raw2, &[]];
    let     mut anyOracle = false;
    USeg::FromLen( 16).Traverse( |mask| {
        let     assign = [
            ( mask & 1) != 0,
            ( mask & 2) != 0,
            ( mask & 4) != 0,
            ( mask & 8) != 0,
        ];
        if evalRaw( &rawEmpty, &assign) { anyOracle = true; }
    });
    jeeves_assert!( ctx, !anyOracle);
    pRaw.AddClause( Arr::Empty()).unwrap();
    jeeves_assert_eq!( ctx, ws.Solve( &pRaw, &SatLimits::default()), SatResult::Unsat);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, ArithExtremeBoundsAndConflictVerification, |ctx| {
    // 1. False guard on x <= i128::MIN -> ComplementBound(i128::MIN) == i128::MAX, x = 0 works
    let     minC = DiffConstraint {
        _X: 0, _Y: K_ZERO_INT_VAR, _Bound: i128::MIN, _Lit: Lit::Pos( SatVar( 0)),
    };
    let     mut arith = ArithWorkspace::New();
    match arith.Check( 1, Arr::from( &[minC]), Arr::from( &[false]))
    {
        ArithResult::Sat( vals) => jeeves_assert!( ctx, vals[0] > i128::MIN),
        other => panic!( "Expected Sat for !(x <= i128::MIN), got {:?}", other),
    }

    // 2. Genuine path overflow -> ArithResult::Overflow (distinct from budget/clause limit)
    let     ov0 = DiffConstraint { _X: 0, _Y: 1, _Bound: i128::MIN, _Lit: Lit::Pos( SatVar( 0)) };
    let     ov1 = DiffConstraint { _X: 1, _Y: K_ZERO_INT_VAR, _Bound: i128::MIN, _Lit: Lit::Pos( SatVar( 0)) };
    jeeves_assert_eq!( ctx,
        arith.Check( 2, Arr::from( &[ov0, ov1]), Arr::from( &[true])),
        ArithResult::Overflow);

    // 3. Clause append limit in SMT preserves UnknownReason::ClauseInsertion
    let     mut prob = SmtProblem::New();
    let     x = prob.NewIntVar();
    let     y = prob.NewIntVar();
    let     v0 = prob.NewBoolVar().unwrap();
    let     v1 = prob.NewBoolVar().unwrap();
    prob.AddDiffConstraint( x, y, 3, Lit::Pos( v0)).unwrap();
    prob.AddDiffConstraint( y, x, -4, Lit::Pos( v1)).unwrap();
    prob.AddClause( Arr::from( &[Lit::Pos( v0)])).unwrap();
    prob.AddClause( Arr::from( &[Lit::Pos( v1)])).unwrap();
    prob.SetSatLimits( 16, 2, 16); // No room for learned blocking clause
    let     mut smt = SmtWorkspace::New();
    match smt.Solve( &mut prob, &SatLimits::default())
    {
        SmtResult::Unknown { _Reason, .. } =>
            jeeves_assert!( ctx, matches!( _Reason, UnknownReason::ClauseInsertion( _))),
        other => panic!( "Expected ClauseInsertion, got {:?}", other),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Metron, SmtPerformanceBaseline, |ctx| {
    use std::time::Instant;

    let     t0 = Instant::now();
    let     mut prob = SmtProblem::New();
    let     x = prob.NewIntVar();
    let     y = prob.NewIntVar();
    let     z = prob.NewIntVar();
    let     g1 = prob.NewBoolVar().unwrap();
    let     g2 = prob.NewBoolVar().unwrap();
    let     g3 = prob.NewBoolVar().unwrap();
    prob.AddDiffConstraint( x, y, 2, Lit::Pos( g1)).unwrap();
    prob.AddDiffConstraint( y, z, 3, Lit::Pos( g2)).unwrap();
    prob.AddDiffConstraint( z, x, -6, Lit::Pos( g3)).unwrap(); // sum = -1 if all 3 true
    prob.AddClause( Arr::from( &[Lit::Pos( g1)])).unwrap();
    prob.AddClause( Arr::from( &[Lit::Pos( g2)])).unwrap();
    let     prepElapsed = t0.elapsed();

    let     t1 = Instant::now();
    let     mut ws = SmtWorkspace::New();
    let     res = ws.Solve( &mut prob, &SatLimits::default());
    let     solveElapsed = t1.elapsed();
    match res
    {
        SmtResult::Sat( model) =>
        {
            jeeves_assert!( ctx, model._Ints[x] - model._Ints[y] <= 2);
            jeeves_assert!( ctx, model._Ints[y] - model._Ints[z] <= 3);
            jeeves_assert!( ctx, ws.LastTheoryChecks() >= 2);
            jeeves_assert!( ctx, ws.LastLearnedClauses() >= 1);
            let     _ = ( prepElapsed, solveElapsed, ws.LastStats());
        }
        other => panic!( "Expected Sat, got {:?}", other),
    }
});

//-------------------------------------------------------------------------------------------------
