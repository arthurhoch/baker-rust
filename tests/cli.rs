use std::fs;
use std::path::Path;
use std::process::Command;

fn baker(home: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_baker-rust"))
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .output()
        .unwrap()
}

#[test]
fn help_never_executes_a_command() {
    let home = std::env::temp_dir().join(format!("baker-help-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    for cmd in [
        "configs", "encrypt", "genkey", "pull", "recipes", "rm", "run",
    ] {
        let output = baker(&home, &[cmd, "--help"]);
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
    }
    assert!(baker(&home, &["--verbose"]).status.success());
    assert!(!baker(&home, &["unknown"]).status.success());
    assert!(!baker(&home, &["encrypt"]).status.success());
    assert!(!baker(&home, &["run", "dev:v1", "--path", "test.cfg"])
        .status
        .success());
    assert!(!home.join(".baker").exists());
    fs::write(home.join(".bakerc"), "REPOSITORY_AUTH='Basic example=='\n").unwrap();
    for args in [vec!["configs"], vec!["configs", "-a"]] {
        let output = baker(&home, &args);
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("REPOSITORY_AUTH=[redacted]"));
        assert!(!stdout.contains("example=="));
    }
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn bakercm_secrets_and_dependent_templates() {
    let home = std::env::temp_dir().join(format!("baker-run-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    fs::write(
        home.join(".bakerc"),
        "STORAGE_KEY_PATH='~/keys/demo' # test\n",
    )
    .unwrap();
    let output = baker(&home, &["genkey", "pão"]);
    assert!(output.status.success());
    let key = fs::read_to_string(home.join("keys/demo")).unwrap();
    assert!(!String::from_utf8_lossy(&output.stdout).contains(&key));

    // Generated with bakercm 0.4.5 and the passphrase above.
    let cipher =
        r"e3581623331eddfc5f033cb7e878afa3\183236797569ba1c1b2335d104944104\01e0d1f7bd9f186f";
    fs::write(home.join("input.tpl"), r"{{ TOKEN }} {{\ keep }}").unwrap();
    let mut cfg = String::from("[first:template]\ntemplate=input.tpl\nmode=0600\n");
    #[cfg(unix)]
    {
        use nix::unistd::{getgid, getuid, Group, User};
        let user = User::from_uid(getuid()).unwrap().unwrap().name;
        let group = Group::from_gid(getgid()).unwrap().unwrap().name;
        cfg.push_str(&format!("user={user}\ngroup={group}\n"));
    }
    cfg.push_str(&format!(
        "[first:secrets]\ntoken={cipher}\n[copy:template]\ntemplate=input\npath=output\n"
    ));
    fs::write(home.join("test.cfg"), &cfg).unwrap();
    let output = baker(&home, &["run", "--path", "test.cfg"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(home.join("output")).unwrap(),
        "chave-ç {{ keep }}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in ["input", "keys/demo"] {
            assert_eq!(
                fs::metadata(home.join(path)).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        fs::write(home.join("test.cfg"), cfg.replace("0600", "0899")).unwrap();
        fs::write(home.join("input"), "preserve").unwrap();
        assert!(!baker(&home, &["run", "--path", "test.cfg"])
            .status
            .success());
        assert_eq!(fs::read_to_string(home.join("input")).unwrap(), "preserve");
    }
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn encrypt_file_preserves_comments_and_line_endings() {
    let home = std::env::temp_dir().join(format!("baker-encrypt-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    fs::write(home.join(".bakerc"), "ENCODING=iso-8859-1\n").unwrap();
    fs::write(home.join("example.tpl"), "{{ name }}").unwrap();
    let path = home.join("test.cfg");
    fs::write(
        &path,
        b"[dev:template]\r\ntemplate=example.tpl\r\n[dev:secrets]\r\n# note\r\nNAME: caf\xe9\r\n",
    )
    .unwrap();
    assert!(baker(&home, &["genkey", "pão"]).status.success());
    assert!(baker(&home, &["encrypt", "--file", "test.cfg"])
        .status
        .success());
    let contents = fs::read_to_string(&path).unwrap();
    assert!(contents.contains("# note\r\nNAME = "));
    assert!(contents.ends_with("\r\n"));
    assert!(baker(&home, &["run", "--path", "test.cfg"])
        .status
        .success());
    assert_eq!(fs::read_to_string(home.join("example")).unwrap(), "café");
    for invalid in ["", "garbage", "[dev:template]\ntemplate=a\ntemplate=b"] {
        fs::write(&path, invalid).unwrap();
        assert!(!baker(&home, &["encrypt", "--file", "test.cfg"])
            .status
            .success());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn ini_defaults_interpolation_and_multiline_secrets() {
    let home = std::env::temp_dir().join(format!("baker-ini-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let path = home.join("example.cfg");
    fs::write(home.join("msg.tpl"), "{{ text }}\n{{ password }}").unwrap();
    let recipe = "[DEFAULT]\nregion=br\n[app:template]\ntemplate=msg.tpl\n[app:variables]\ntext=%(host)s\n  100%%\nhost=%(region)s.example\n[app:secrets]\npassword=line1\n  line2\n";
    fs::write(&path, recipe).unwrap();
    assert!(baker(&home, &["genkey", "test"]).status.success());
    assert!(baker(&home, &["encrypt", "--file", "example.cfg"])
        .status
        .success());
    assert!(!fs::read_to_string(&path).unwrap().contains("line2"));
    assert!(baker(&home, &["run", "--path", "example.cfg"])
        .status
        .success());
    assert_eq!(
        fs::read_to_string(home.join("msg")).unwrap(),
        "br.example\n100%\nline1\nline2"
    );
    for invalid in ["%(missing)s", "%(text)s"] {
        let bad = recipe.replace("%(host)s", invalid);
        fs::write(&path, &bad).unwrap();
        assert!(!baker(&home, &["encrypt", "--file", "example.cfg"])
            .status
            .success());
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }
    fs::remove_dir_all(home).unwrap();
}
