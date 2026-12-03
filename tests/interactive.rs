use std::{fs, path::Path, process::Command};
fn git(repo: &Path, a: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(repo)
        .args(a)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim_end().into()
}
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}
#[test]
fn sequence_editor_reorders_rewords_squashes_and_drops() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/test-repos");
    fs::create_dir_all(&root).unwrap();
    let dir = tempfile::tempdir_in(root).unwrap();
    let p = dir.path();
    git(p, &["init", "-b", "main"]);
    for (k, v) in [
        ("user.name", "Author"),
        ("user.email", "author@example.invalid"),
        ("commit.gpgSign", "false"),
    ] {
        git(p, &["config", k, v]);
    }
    let mut shas = vec![];
    for name in ["base", "alpha", "bravo", "charlie", "delta"] {
        fs::write(p.join(name), name).unwrap();
        git(p, &["add", "--", name]);
        git(p, &["commit", "-m", name]);
        shas.push(git(p, &["rev-parse", "HEAD"]));
    }
    let plan_path = p.join(".git/gitgui-rebase.json");
    let plan = serde_json::json!({"base":shas[0],"head":shas[4],"rows":[
        {"id":shas[2],"op":"reword","message":"renamed bravo"},
        {"id":shas[1],"op":"pick","message":"alpha"},
        {"id":shas[3],"op":"squash","message":"charlie"},
        {"id":shas[4],"op":"drop","message":"delta"}]});
    fs::write(&plan_path, serde_json::to_vec(&plan).unwrap()).unwrap();
    let exe = quoted(Path::new(env!("CARGO_BIN_EXE_GitGui")));
    let plan = quoted(&plan_path);
    let out = Command::new("git")
        .current_dir(p)
        .args(["rebase", "-i", &shas[0]])
        .env(
            "GIT_SEQUENCE_EDITOR",
            format!("{exe} --sequence-editor {plan}"),
        )
        .env("GIT_EDITOR", format!("{exe} --message-editor {plan}"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(git(p, &["rev-list", "--count", "HEAD"]), "3");
    assert_eq!(
        git(p, &["log", "-1", "--format=%s", "HEAD~1"]),
        "renamed bravo"
    );
    assert!(p.join("alpha").is_file() && p.join("bravo").is_file() && p.join("charlie").is_file());
    assert!(!p.join("delta").exists());
}
