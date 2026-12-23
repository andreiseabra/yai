//! A test that forgets `with_home` must not reach the user's own folder.

#[test]
fn a_test_program_gets_a_temporary_home() {
    let home = yai_tools::user_home().expect("home");
    assert!(home.starts_with(std::env::temp_dir()), "{home:?}");
}
