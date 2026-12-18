use super::*;

#[test]
fn slugs_keep_complete_words_and_compatibility_digits() {
    assert_eq!(worktree_name("  Olá, Fósforos ②12  "), "ola-fosforos-212");
    assert_eq!(worktree_name("👋"), "chat");
    assert_eq!(
        worktree_name("abcdefghijklmnopqrstuvwxyzaa b c"),
        "abcdefghijklmnopqrstuvwxyzaa-b"
    );
}
