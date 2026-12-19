// context.rs -----------------------------------------------------------------------------------------------------------------

//-----------------------------------------------------------------------------------------------------------------------------
// TestKind — categorizes the test case execution target.

// Per-run assertion counters, test categories, and static test registration records.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestKind {
    Test,
    Console,
    Example,
}

//-----------------------------------------------------------------------------------------------------------------------------
/// Per-run state passed to tests, carrying assertion settings and accumulated assertion results.
pub struct TestContext {
    pub kind: TestKind,
    pub verbosity: i32,
    pub asserts_enabled: bool,
    pub console_output: bool,
    pub assert_count: usize,
    pub pass_count: usize,
    pub fail_count: usize,
    pub current_suite: &'static str,
    pub current_name: &'static str,
}

//-----------------------------------------------------------------------------------------------------------------------------

impl TestContext {
    // Construct TestContext
    pub fn new(
        suite: &'static str, name: &'static str, kind: TestKind, verbosity: i32,
        asserts_enabled: bool, console_output: bool,
    ) -> Self {
        Self {
            kind,
            verbosity,
            asserts_enabled,
            console_output,
            assert_count: 0,
            pass_count: 0,
            fail_count: 0,
            current_suite: suite,
            current_name: name,
        }
    }
}

//-------------------------------------------------------------------------------------------------
/// Static registration record carrying a test's suite, name, kind, and execution callback.
/// Cove collects the descriptors through inventory.
pub struct TestCase {
    pub suite: &'static str,
    pub name: &'static str,
    pub kind: TestKind,
    pub func: fn(&mut TestContext),
}
inventory::collect!(TestCase);

//-------------------------------------------------------------------------------------------------
// StandardTestGuard — preserves Cove's serial execution under Rust's parallel test harness.
#[doc(hidden)]
pub fn StandardTestGuard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

//-------------------------------------------------------------------------------------------------
