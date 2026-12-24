use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{env, io, thread};

use php2rs_compatibility_tools::test_support::{CurrentDir, global_lock};

#[test]
fn a_named_lock_runs_holders_one_at_a_time() {
    static INSIDE: AtomicUsize = AtomicUsize::new(0);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            thread::spawn(|| {
                let _lock = global_lock("test: one at a time");
                assert_eq!(INSIDE.fetch_add(1, Ordering::SeqCst), 0);
                thread::sleep(Duration::from_millis(5));
                INSIDE.fetch_sub(1, Ordering::SeqCst);
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn different_names_do_not_wait_for_each_other() {
    let _a = global_lock("test: a");
    let _b = global_lock("test: b");
}

#[test]
fn a_panicking_holder_does_not_block_the_next() {
    let result = thread::spawn(|| {
        let _lock = global_lock("test: poisoned");
        panic!("the test failed while holding the lock");
    })
    .join();
    assert!(result.is_err());
    let _lock = global_lock("test: poisoned");
}

#[test]
fn current_dir_moves_and_comes_back() -> io::Result<()> {
    let target = env::temp_dir().canonicalize()?;
    let before = {
        let guard = CurrentDir::enter(&target)?;
        assert_eq!(env::current_dir()?.canonicalize()?, target);
        guard.previous().to_owned()
    };
    let _hold = CurrentDir::hold()?;
    assert_eq!(env::current_dir()?, before);
    Ok(())
}

#[test]
fn current_dir_reports_a_missing_directory() -> io::Result<()> {
    let before = {
        let _hold = CurrentDir::hold()?;
        env::current_dir()?
    };
    assert!(CurrentDir::enter("/no/such/directory/php2rust").is_err());
    let _hold = CurrentDir::hold()?;
    assert_eq!(env::current_dir()?, before);
    Ok(())
}
