mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::TempDir;

const TARGET: &str = "x86_64-unknown-linux-musl";

const FAKE_HERDR: &str = r#"#!/bin/sh
state="$FAKE_HERDR_STATE"
printf '%s\n' "$*" >> "$state/calls"
if [ "$1" = "--version" ]; then
  cat "$state/version" 2>/dev/null || echo "herdr 0.9.5"
  exit 0
fi
[ -f "$state/signal-parent-on-$2" ] && kill -INT "$PPID"
case "$1 $2" in
  "plugin list")
    if [ -f "$state/list-output" ]; then
      cat "$state/list-output"
      exit 0
    fi
    if [ -f "$state/no-json" ]; then
      case " $* " in
        *" --json "* | *" --plugin "*) echo "error: unexpected argument" >&2; exit 2 ;;
      esac
      if [ -f "$state/root" ]; then
        printf '1 plugins installed:\n- dev.codemap (codeMap) enabled [%s:%s]\n  config: /nowhere\n' "$(cat "$state/kind")" "$(cat "$state/root")"
      else
        echo "No plugins installed."
      fi
      exit 0
    fi
    if [ -f "$state/root" ]; then
      printf '{"id":"cli:plugin","result":{"plugins":[{"enabled":true,"manifest_path":"%s/herdr-plugin.toml","min_herdr_version":"0.9.0","name":"codeMap","plugin_id":"dev.codemap","plugin_root":"%s","source":{"kind":"%s"},"version":"0.1.0"}],"type":"plugin_list"}}\n' "$(cat "$state/root")" "$(cat "$state/root")" "$(cat "$state/kind")"
    else
      echo '{"id":"cli:plugin","result":{"plugins":[],"type":"plugin_list"}}'
    fi
    ;;
  "plugin link")
    [ -f "$3/herdr-plugin.toml" ] || { echo "no manifest in $3" >&2; exit 1; }
    [ -f "$state/link-fails-for-$(basename "$3")" ] && { echo "link refused" >&2; exit 1; }
    printf '%s' "$3" > "$state/root"
    printf 'local' > "$state/kind"
    printf '{"id":"cli:plugin","result":{"plugin":{"plugin_id":"dev.codemap","plugin_root":"%s"},"type":"plugin_linked"}}\n' "$3"
    ;;
  "plugin unlink" | "plugin uninstall")
    [ -f "$state/$2-fails" ] && { echo '{"id":"cli:plugin","error":{"code":"server_not_running","message":"no herdr server is running"}}'; exit 1; }
    rm -f "$state/root" "$state/kind"
    ;;
  "config check")
    count=$(( $(cat "$state/checks" 2>/dev/null || echo 0) + 1 ))
    echo "$count" > "$state/checks"
    if grep -qx "$count" "$state/failing-checks" 2>/dev/null; then
      echo "config: issues found"
      exit 1
    fi
    echo "config: ok"
    ;;
  *)
    echo "fake herdr: unexpected $*" >&2
    exit 64
    ;;
esac
"#;

const FAKE_UNAME: &str = r#"#!/bin/sh
case "$1" in
  -s) cat "$FAKE_HERDR_STATE/uname-s" ;;
  -m) cat "$FAKE_HERDR_STATE/uname-m" ;;
  *) cat "$FAKE_HERDR_STATE/uname-s" ;;
esac
"#;

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh")
}

fn repository_manifest() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("herdr-plugin.toml")
}

fn write_file(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn write_executable(path: &Path, content: &str) {
    write_file(path, content);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn run_checked(cmd: &mut Command) {
    let out = cmd.output().expect("command runs");
    assert!(
        out.status.success(),
        "{cmd:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn sha256_hex(file: &Path) -> String {
    let tool: &[&str] = if which("sha256sum").is_some() {
        &["sha256sum"]
    } else {
        &["shasum", "-a", "256"]
    };
    let out = Command::new(tool[0])
        .args(&tool[1..])
        .arg(file)
        .output()
        .expect("a sha256 tool runs");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn which(program: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(program))
            .find(|candidate| candidate.is_file())
    })
}

fn path_without_herdr() -> String {
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let kept: Vec<PathBuf> = std::env::split_paths(&paths)
        .filter(|dir| !dir.join("herdr").exists())
        .collect();
    std::env::join_paths(kept)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

struct Run {
    out: Output,
}

impl Run {
    fn ok(&self) -> bool {
        self.out.status.success()
    }

    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.out.stdout).into_owned()
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.out.stderr).into_owned()
    }

    fn assert_ok(&self) {
        assert!(
            self.ok(),
            "install.sh failed\nstdout:\n{}\nstderr:\n{}",
            self.stdout(),
            self.stderr()
        );
    }

    fn assert_failed(&self) {
        assert!(
            !self.ok(),
            "install.sh should have failed\nstdout:\n{}\nstderr:\n{}",
            self.stdout(),
            self.stderr()
        );
    }
}

struct Sandbox {
    dir: TempDir,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let sandbox = Sandbox {
            dir: TempDir::new(&format!("install-{name}")),
        };
        for sub in [
            "home", "data", "config", "state", "tmp", "releases", "fake", "build",
        ] {
            fs::create_dir_all(sandbox.root().join(sub)).unwrap();
        }
        write_executable(&sandbox.bin().join("herdr"), FAKE_HERDR);
        write_executable(&sandbox.bin().join("uname"), FAKE_UNAME);
        sandbox.set_platform("Linux", "x86_64");
        sandbox
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn bin(&self) -> PathBuf {
        self.root().join("bin")
    }

    fn fake(&self) -> PathBuf {
        self.root().join("fake")
    }

    fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    fn install_root(&self) -> PathBuf {
        self.root().join("data").join("codemap")
    }

    fn version_dir(&self, tag: &str) -> PathBuf {
        self.install_root().join("versions").join(tag)
    }

    fn config(&self) -> PathBuf {
        self.root().join("config").join("herdr").join("config.toml")
    }

    fn set_platform(&self, os: &str, machine: &str) {
        write_file(&self.fake().join("uname-s"), &format!("{os}\n"));
        write_file(&self.fake().join("uname-m"), &format!("{machine}\n"));
    }

    fn set_herdr_version(&self, version: &str) {
        write_file(&self.fake().join("version"), &format!("herdr {version}\n"));
    }

    fn set_installed(&self, kind: &str, root: &Path) {
        write_file(&self.fake().join("root"), &root.display().to_string());
        write_file(&self.fake().join("kind"), kind);
    }

    fn installed(&self) -> Option<(String, PathBuf)> {
        let root = fs::read_to_string(self.fake().join("root")).ok()?;
        Some((read(&self.fake().join("kind")), PathBuf::from(root)))
    }

    fn flag(&self, name: &str) {
        write_file(&self.fake().join(name), "");
    }

    fn set_list_output(&self, output: &str) {
        write_file(&self.fake().join("list-output"), output);
    }

    fn fail_config_checks(&self, numbers: &str) {
        write_file(&self.fake().join("failing-checks"), numbers);
    }

    fn herdr_calls(&self) -> Vec<String> {
        read(&self.fake().join("calls"))
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn mutating_calls(&self) -> Vec<String> {
        self.herdr_calls()
            .into_iter()
            .filter(|call| {
                call.starts_with("plugin link")
                    || call.starts_with("plugin unlink")
                    || call.starts_with("plugin uninstall")
            })
            .collect()
    }

    fn plugin_tree(&self, tag: &str, top: &str) -> PathBuf {
        self.plugin_tree_with(tag, top, &read(&repository_manifest()))
    }

    fn plugin_tree_with(&self, tag: &str, top: &str, manifest: &str) -> PathBuf {
        let build = self.root().join("build").join(tag);
        let plugin = build.join(top);
        write_file(&plugin.join("herdr-plugin.toml"), manifest);
        write_executable(
            &plugin.join("target/release/codemap"),
            &format!("#!/bin/sh\necho codemap {tag}\n"),
        );
        write_file(&plugin.join("README.md"), "codeMap\n");
        write_file(&plugin.join("docs/keys.md"), "keys\n");
        build
    }

    fn release_dir(&self, tag: &str) -> PathBuf {
        let dir = self.root().join("releases").join("download").join(tag);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn top(tag: &str) -> String {
        format!("codemap-{tag}-{TARGET}")
    }

    fn archive(&self, tag: &str) -> PathBuf {
        self.release_dir(tag)
            .join(format!("{}.tar.gz", Self::top(tag)))
    }

    fn write_checksum(&self, tag: &str) {
        let archive = self.archive(tag);
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        write_file(
            &archive.with_file_name(format!("{name}.sha256")),
            &format!("{}  {name}\n", sha256_hex(&archive)),
        );
        write_file(&self.root().join("releases").join("latest"), tag);
    }

    fn publish(&self, tag: &str) {
        self.publish_with_manifest(tag, &read(&repository_manifest()));
    }

    fn publish_with_manifest(&self, tag: &str, manifest: &str) {
        let top = Self::top(tag);
        let build = self.plugin_tree_with(tag, &top, manifest);
        run_checked(
            Command::new("tar")
                .arg("-czf")
                .arg(self.archive(tag))
                .arg("-C")
                .arg(&build)
                .arg(&top),
        );
        self.write_checksum(tag);
    }

    fn command(&self, shell: &str, script: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(shell);
        cmd.arg(script)
            .args(args)
            .env_clear()
            .env(
                "PATH",
                format!("{}:{}", self.bin().display(), path_without_herdr()),
            )
            .env("HOME", self.home())
            .env("XDG_DATA_HOME", self.root().join("data"))
            .env("XDG_CONFIG_HOME", self.root().join("config"))
            .env("XDG_STATE_HOME", self.root().join("state"))
            .env("TMPDIR", self.root().join("tmp"))
            .env("FAKE_HERDR_STATE", self.fake())
            .env(
                "CODEMAP_RELEASES_URL",
                format!("file://{}", self.root().join("releases").display()),
            )
            .current_dir(self.root());
        cmd
    }

    fn run_command(mut cmd: Command) -> Run {
        Run {
            out: cmd.output().expect("sh runs"),
        }
    }

    fn run(&self, args: &[&str]) -> Run {
        Self::run_command(self.command("sh", &script(), args))
    }

    fn run_env(&self, args: &[&str], env: &[(&str, &str)]) -> Run {
        let mut cmd = self.command("sh", &script(), args);
        cmd.envs(env.iter().copied());
        Self::run_command(cmd)
    }

    fn assert_nothing_installed(&self) {
        assert!(
            !self.install_root().exists(),
            "{} should not exist",
            self.install_root().display()
        );
        assert!(
            self.mutating_calls().is_empty(),
            "herdr was changed: {:?}",
            self.mutating_calls()
        );
        assert!(
            fs::read_dir(self.root().join("tmp"))
                .unwrap()
                .next()
                .is_none(),
            "the temporary directory was left behind"
        );
    }
}

fn key_commands(config: &Path) -> Vec<(String, String)> {
    let value: toml::Value = toml::from_str(&read(config)).expect("config is TOML");
    value
        .get("keys")
        .and_then(|keys| keys.get("command"))
        .and_then(|commands| commands.as_array())
        .map(|commands| {
            commands
                .iter()
                .map(|entry| {
                    (
                        entry["key"].as_str().unwrap().to_string(),
                        entry["command"].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn backups(sandbox: &Sandbox) -> Vec<PathBuf> {
    let dir = sandbox.config().parent().unwrap().to_path_buf();
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("config.toml.codemap-backup-")
        })
        .collect();
    found.sort();
    found
}

#[test]
fn fresh_install_links_the_latest_release() {
    let sandbox = Sandbox::new("fresh");
    sandbox.publish("v0.1.0");
    sandbox.publish("v0.2.0");

    let run = sandbox.run(&[]);
    run.assert_ok();

    let linked = sandbox.version_dir("v0.2.0");
    assert_eq!(
        sandbox.installed(),
        Some(("local".to_string(), linked.clone()))
    );
    assert_eq!(
        sandbox.mutating_calls(),
        vec![format!("plugin link {}", linked.display())]
    );
    assert!(linked.join("herdr-plugin.toml").is_file());
    let binary = linked.join("target/release/codemap");
    assert!(fs::metadata(&binary).unwrap().permissions().mode() & 0o111 != 0);
    assert!(sandbox.install_root().join(".codemap-install").is_file());
    assert!(fs::read_dir(sandbox.root().join("tmp"))
        .unwrap()
        .next()
        .is_none());
    let entries: Vec<String> = fs::read_dir(sandbox.install_root())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(!sandbox.config().exists());
}

#[test]
fn install_prints_the_bindings_and_the_mac_key_names() {
    let sandbox = Sandbox::new("next-steps");
    sandbox.publish("v0.2.0");

    let run = sandbox.run(&[]);
    run.assert_ok();

    let out = run.stdout();
    for command in [
        "dev.codemap.open",
        "dev.codemap.files",
        "dev.codemap.customisations",
        "dev.codemap.git",
    ] {
        assert!(out.contains(&format!("command = \"{command}\"")), "{out}");
    }
    assert_eq!(out.matches("[[keys.command]]").count(), 4, "{out}");
    assert!(
        out.contains(&sandbox.config().display().to_string()),
        "{out}"
    );
    assert!(out.contains("herdr config check"), "{out}");
    assert!(out.contains("herdr server reload-config"), "{out}");
    assert!(out.contains("Control (⌃)"), "{out}");
    assert!(out.contains("Option (⌥)"), "{out}");
    assert!(!out.contains('\u{1b}'), "colour codes in {out}");
    assert!(!sandbox.config().exists());
}

#[test]
fn the_printed_bindings_are_the_ones_in_docs_keys() {
    let sandbox = Sandbox::new("docs-keys");
    sandbox.publish("v0.2.0");
    let docs = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/keys.md"));
    let block = docs
        .split("```toml\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("docs/keys.md has a toml block");

    let run = sandbox.run(&[]);
    run.assert_ok();

    assert!(
        run.stdout().contains(block),
        "docs/keys.md:\n{block}\ninstall.sh printed:\n{}",
        run.stdout()
    );
}

#[test]
fn a_version_is_chosen_with_the_flag_or_the_variable() {
    let sandbox = Sandbox::new("pinned");
    sandbox.publish("v0.1.0");
    sandbox.publish("v0.2.0");

    sandbox.run(&["--version", "v0.1.0"]).assert_ok();
    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(sandbox.version_dir("v0.1.0"))
    );

    sandbox
        .run_env(&[], &[("CODEMAP_VERSION", "0.2.0")])
        .assert_ok();
    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(sandbox.version_dir("v0.2.0"))
    );
}

#[test]
fn a_missing_release_installs_nothing() {
    let sandbox = Sandbox::new("missing-release");
    sandbox.publish("v0.2.0");

    let run = sandbox.run(&["--version", "v9.9.9"]);
    run.assert_failed();
    assert!(run.stderr().contains("v9.9.9"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
}

#[test]
fn a_wrong_checksum_installs_and_links_nothing() {
    let sandbox = Sandbox::new("checksum");
    sandbox.publish("v0.2.0");
    let archive = sandbox.archive("v0.2.0");
    let name = archive.file_name().unwrap().to_string_lossy().into_owned();
    write_file(
        &archive.with_file_name(format!("{name}.sha256")),
        &format!("{}  {name}\n", "0".repeat(64)),
    );

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(run.stderr().contains("SHA-256"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
}

#[test]
fn an_unsupported_platform_points_at_the_source_install() {
    let sandbox = Sandbox::new("platform");
    sandbox.publish("v0.2.0");
    sandbox.set_platform("FreeBSD", "amd64");

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr()
            .contains("herdr plugin install Jenish-Shobhit/codeMap"),
        "{}",
        run.stderr()
    );
    sandbox.assert_nothing_installed();
}

#[test]
fn each_supported_platform_asks_for_its_own_archive() {
    let sandbox = Sandbox::new("targets");
    for (os, machine, target) in [
        ("Linux", "x86_64", "x86_64-unknown-linux-musl"),
        ("Linux", "aarch64", "aarch64-unknown-linux-musl"),
        ("Darwin", "arm64", "aarch64-apple-darwin"),
    ] {
        sandbox.set_platform(os, machine);
        let run = sandbox.run(&["--version", "v0.3.0"]);
        run.assert_failed();
        assert!(
            run.stderr()
                .contains(&format!("codemap-v0.3.0-{target}.tar.gz")),
            "{os} {machine}: {}",
            run.stderr()
        );
    }
}

#[test]
fn missing_herdr_says_where_to_get_it() {
    let sandbox = Sandbox::new("no-herdr");
    sandbox.publish("v0.2.0");
    fs::remove_file(sandbox.bin().join("herdr")).unwrap();

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr().contains("https://herdr.dev"),
        "{}",
        run.stderr()
    );
    assert!(!sandbox.install_root().exists());
}

#[test]
fn a_herdr_older_than_the_manifest_asks_installs_nothing() {
    let sandbox = Sandbox::new("old-herdr");
    sandbox.publish("v0.2.0");
    sandbox.set_herdr_version("0.8.9");

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(run.stderr().contains("0.9.0"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
}

#[test]
fn a_plugin_linked_from_elsewhere_is_refused_without_force() {
    let sandbox = Sandbox::new("foreign");
    sandbox.publish("v0.2.0");
    let checkout = sandbox.root().join("checkout");
    write_file(
        &checkout.join("herdr-plugin.toml"),
        "id = \"dev.codemap\"\n",
    );
    sandbox.set_installed("local", &checkout);

    let run = sandbox.run(&[]);
    run.assert_failed();
    let err = run.stderr();
    assert!(err.contains(&checkout.display().to_string()), "{err}");
    assert!(err.contains("herdr plugin unlink dev.codemap"), "{err}");
    assert!(err.contains("--force"), "{err}");
    sandbox.assert_nothing_installed();
    assert_eq!(sandbox.installed(), Some(("local".to_string(), checkout)));
}

#[test]
fn force_replaces_a_plugin_linked_from_elsewhere_and_keeps_its_files() {
    let sandbox = Sandbox::new("foreign-force");
    sandbox.publish("v0.2.0");
    let checkout = sandbox.root().join("checkout");
    write_file(
        &checkout.join("herdr-plugin.toml"),
        "id = \"dev.codemap\"\n",
    );
    sandbox.set_installed("local", &checkout);

    sandbox.run(&["--force"]).assert_ok();

    let linked = sandbox.version_dir("v0.2.0");
    assert_eq!(
        sandbox.mutating_calls(),
        vec![format!("plugin link {}", linked.display())]
    );
    assert_eq!(sandbox.installed(), Some(("local".to_string(), linked)));
    assert!(checkout.join("herdr-plugin.toml").is_file());
}

#[test]
fn a_github_install_is_refused_then_uninstalled_with_force() {
    let sandbox = Sandbox::new("github");
    sandbox.publish("v0.2.0");
    let managed = sandbox.root().join("herdr-managed");
    sandbox.set_installed("github", &managed);

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr().contains("herdr plugin uninstall dev.codemap"),
        "{}",
        run.stderr()
    );
    sandbox.assert_nothing_installed();

    sandbox.run(&["--force"]).assert_ok();
    assert_eq!(
        sandbox.mutating_calls(),
        vec![
            "plugin uninstall dev.codemap".to_string(),
            format!("plugin link {}", sandbox.version_dir("v0.2.0").display()),
        ]
    );
}

#[test]
fn an_update_replaces_the_earlier_install_of_this_script() {
    let sandbox = Sandbox::new("update");
    sandbox.publish("v0.1.0");
    sandbox.run(&[]).assert_ok();
    let old = sandbox.version_dir("v0.1.0");
    assert!(old.is_dir());

    sandbox.publish("v0.2.0");
    let run = sandbox.run(&[]);
    run.assert_ok();

    let new = sandbox.version_dir("v0.2.0");
    assert_eq!(
        sandbox.mutating_calls(),
        vec![
            format!("plugin link {}", old.display()),
            format!("plugin link {}", new.display()),
        ]
    );
    assert_eq!(sandbox.installed(), Some(("local".to_string(), new)));
    assert!(!old.exists(), "the old version was kept");
    assert!(!run.stderr().contains("--force"), "{}", run.stderr());
    assert!(!run.stdout().contains("plugin_linked"), "{}", run.stdout());
}

#[test]
fn reinstalling_the_same_version_replaces_it() {
    let sandbox = Sandbox::new("reinstall");
    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    let linked = sandbox.version_dir("v0.2.0");
    fs::remove_file(linked.join("README.md")).unwrap();

    sandbox.run(&[]).assert_ok();
    assert!(linked.join("README.md").is_file());
    assert_eq!(sandbox.installed(), Some(("local".to_string(), linked)));
}

#[test]
fn the_text_listing_is_read_when_json_is_not_supported() {
    let sandbox = Sandbox::new("text-listing");
    write_file(&sandbox.fake().join("no-json"), "");
    sandbox.publish("v0.1.0");
    sandbox.run(&[]).assert_ok();

    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(sandbox.version_dir("v0.2.0"))
    );

    let checkout = sandbox.root().join("checkout");
    sandbox.set_installed("local", &checkout);
    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr().contains(&checkout.display().to_string()),
        "{}",
        run.stderr()
    );
}

#[test]
fn a_failed_link_puts_the_previous_version_back() {
    let sandbox = Sandbox::new("link-fails");
    sandbox.publish("v0.1.0");
    sandbox.run(&[]).assert_ok();
    sandbox.publish("v0.2.0");
    write_file(&sandbox.fake().join("link-fails-for-v0.2.0"), "");

    sandbox.run(&[]).assert_failed();

    let old = sandbox.version_dir("v0.1.0");
    assert_eq!(
        sandbox.installed(),
        Some(("local".to_string(), old.clone()))
    );
    assert!(old.join("herdr-plugin.toml").is_file());
    assert!(!sandbox.version_dir("v0.2.0").exists());
}

#[test]
fn keys_add_the_four_bindings_to_a_missing_config() {
    let sandbox = Sandbox::new("keys-empty");
    sandbox.publish("v0.2.0");

    let run = sandbox.run(&["--keys"]);
    run.assert_ok();

    assert_eq!(
        key_commands(&sandbox.config()),
        vec![
            ("ctrl+alt+m".to_string(), "dev.codemap.open".to_string()),
            ("ctrl+alt+e".to_string(), "dev.codemap.files".to_string()),
            (
                "ctrl+alt+k".to_string(),
                "dev.codemap.customisations".to_string()
            ),
            ("ctrl+alt+g".to_string(), "dev.codemap.git".to_string()),
        ]
    );
    assert!(sandbox.herdr_calls().contains(&"config check".to_string()));
    assert!(
        run.stdout().contains("herdr server reload-config"),
        "{}",
        run.stdout()
    );
}

#[test]
fn keys_back_up_the_config_before_changing_it() {
    let sandbox = Sandbox::new("keys-backup");
    sandbox.publish("v0.2.0");
    let original = "[ui]\nsidebar_width = 30\n";
    write_file(&sandbox.config(), original);

    sandbox.run(&["--keys"]).assert_ok();

    let found = backups(&sandbox);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(read(&found[0]), original);
    let config = read(&sandbox.config());
    assert!(config.starts_with(original), "{config}");
    assert_eq!(key_commands(&sandbox.config()).len(), 4);
}

#[test]
fn keys_skip_an_action_that_is_already_bound() {
    let sandbox = Sandbox::new("keys-bound");
    sandbox.publish("v0.2.0");
    write_file(
        &sandbox.config(),
        "[[keys.command]]\nkey = \"prefix+f\"\ntype = \"plugin_action\"\ncommand = \"dev.codemap.files\"\n",
    );

    let run = sandbox.run(&["--keys"]);
    run.assert_ok();

    let commands = key_commands(&sandbox.config());
    assert_eq!(commands.len(), 4, "{commands:?}");
    assert_eq!(
        commands
            .iter()
            .filter(|(_, command)| command == "dev.codemap.files")
            .count(),
        1
    );
    assert!(!commands.iter().any(|(key, _)| key == "ctrl+alt+e"));
    assert!(
        run.stdout().contains("dev.codemap.files: already bound"),
        "{}",
        run.stdout()
    );
}

#[test]
fn keys_skip_a_chord_that_is_already_taken() {
    let sandbox = Sandbox::new("keys-chord");
    sandbox.publish("v0.2.0");
    write_file(
        &sandbox.config(),
        "[[keys.command]]\nkey = \"alt+ctrl+g\"\ntype = \"shell\"\ncommand = \"lazygit\"\n",
    );

    let run = sandbox.run(&["--keys"]);
    run.assert_ok();

    let commands = key_commands(&sandbox.config());
    assert_eq!(commands.len(), 4, "{commands:?}");
    assert!(!commands
        .iter()
        .any(|(_, command)| command == "dev.codemap.git"));
    let out = run.stdout();
    assert!(
        out.contains("skipped  ctrl+alt+g for dev.codemap.git"),
        "{out}"
    );
    assert!(out.contains("line 2"), "{out}");
    assert!(out.contains("pick a free key"), "{out}");
    assert!(
        out.contains("free key for it in {}; see https://github.com/Jenish-Shobhit/codeMap/blob/main/docs/keys.md"
            .replace("{}", &sandbox.config().display().to_string())
            .as_str()),
        "{out}"
    );
}

#[test]
fn keys_change_nothing_when_every_action_is_bound() {
    let sandbox = Sandbox::new("keys-nothing");
    sandbox.publish("v0.2.0");
    let mut original = String::new();
    for action in ["open", "files", "customisations", "git"] {
        original.push_str(&format!(
            "[[keys.command]]\nkey = \"prefix+{}\"\ntype = \"plugin_action\"\ncommand = \"dev.codemap.{action}\"\n\n",
            &action[..1]
        ));
    }
    write_file(&sandbox.config(), &original);

    let run = sandbox.run(&["--keys"]);
    run.assert_ok();

    assert_eq!(read(&sandbox.config()), original);
    assert!(backups(&sandbox).is_empty());
    assert!(run.stdout().contains("Nothing to add"), "{}", run.stdout());
    assert!(!sandbox.herdr_calls().contains(&"config check".to_string()));
}

#[test]
fn keys_restore_the_config_when_the_check_fails() {
    let sandbox = Sandbox::new("keys-restore");
    sandbox.publish("v0.2.0");
    let original = "[ui]\nsidebar_width = 30\n";
    write_file(&sandbox.config(), original);
    sandbox.fail_config_checks("2\n");

    let run = sandbox.run(&["--keys"]);
    run.assert_failed();

    assert_eq!(read(&sandbox.config()), original);
    assert!(run.stderr().contains("restored"), "{}", run.stderr());
    assert_eq!(
        sandbox
            .herdr_calls()
            .iter()
            .filter(|call| *call == "config check")
            .count(),
        2
    );
    assert!(sandbox.version_dir("v0.2.0").is_dir());
}

#[test]
fn keys_leave_a_config_alone_that_already_fails_the_check() {
    let sandbox = Sandbox::new("keys-broken");
    sandbox.publish("v0.2.0");
    let original = "[ui]\nsidebar_width = 30\n";
    write_file(&sandbox.config(), original);
    sandbox.fail_config_checks("1\n");

    let run = sandbox.run(&["--keys"]);
    run.assert_failed();

    assert_eq!(read(&sandbox.config()), original);
    assert!(backups(&sandbox).is_empty());
}

#[test]
fn keys_follow_herdr_config_path() {
    let sandbox = Sandbox::new("keys-env");
    sandbox.publish("v0.2.0");
    let elsewhere = sandbox.root().join("elsewhere.toml");
    let elsewhere_text = elsewhere.display().to_string();

    sandbox
        .run_env(&["--keys"], &[("HERDR_CONFIG_PATH", &elsewhere_text)])
        .assert_ok();

    assert_eq!(key_commands(&elsewhere).len(), 4);
    assert!(!sandbox.config().exists());
}

#[test]
fn uninstall_removes_only_its_own_files() {
    let sandbox = Sandbox::new("uninstall");
    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    let neighbour = sandbox.root().join("data").join("other-tool");
    write_file(&neighbour, "keep\n");
    write_file(&sandbox.config(), "[ui]\n");
    let state = sandbox
        .root()
        .join("state/herdr/plugins/dev.codemap/panes.json");
    write_file(&state, "{}\n");

    let run = sandbox.run(&["--uninstall"]);
    run.assert_ok();

    assert_eq!(sandbox.installed(), None);
    assert!(sandbox
        .mutating_calls()
        .contains(&"plugin unlink dev.codemap".to_string()));
    assert!(!sandbox.install_root().exists());
    assert_eq!(read(&neighbour), "keep\n");
    assert_eq!(read(&sandbox.config()), "[ui]\n");
    assert!(state.is_file());
    assert!(run.stdout().contains("Left alone"), "{}", run.stdout());
}

#[test]
fn uninstall_leaves_a_plugin_linked_from_elsewhere() {
    let sandbox = Sandbox::new("uninstall-foreign");
    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    let checkout = sandbox.root().join("checkout");
    sandbox.set_installed("local", &checkout);
    let calls_before = sandbox.mutating_calls().len();

    sandbox.run(&["--uninstall"]).assert_ok();

    assert_eq!(sandbox.mutating_calls().len(), calls_before);
    assert_eq!(sandbox.installed(), Some(("local".to_string(), checkout)));
    assert!(!sandbox.install_root().exists());
}

#[test]
fn a_directory_the_script_did_not_make_is_never_used_or_deleted() {
    let sandbox = Sandbox::new("foreign-dir");
    sandbox.publish("v0.2.0");
    let mine = sandbox.root().join("mine");
    write_file(&mine.join("notes.txt"), "mine\n");
    let dir = mine.display().to_string();

    sandbox.run(&["--dir", &dir]).assert_failed();
    sandbox.run(&["--dir", &dir, "--uninstall"]).assert_failed();

    assert_eq!(read(&mine.join("notes.txt")), "mine\n");
    assert_eq!(fs::read_dir(&mine).unwrap().count(), 1);
    assert!(sandbox.mutating_calls().is_empty());
}

#[test]
fn the_install_directory_can_be_chosen() {
    let sandbox = Sandbox::new("dir");
    sandbox.publish("v0.2.0");
    let chosen = sandbox.root().join("plugins").join("codemap");
    let chosen_text = chosen.display().to_string();

    sandbox
        .run_env(&[], &[("CODEMAP_INSTALL_DIR", &chosen_text)])
        .assert_ok();

    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(chosen.join("versions").join("v0.2.0"))
    );
    assert!(!sandbox.install_root().exists());
}

#[test]
fn a_truncated_script_does_nothing() {
    let sandbox = Sandbox::new("truncated");
    sandbox.publish("v0.2.0");
    let full = read(&script());
    let last_line = full.trim_end_matches('\n').rfind('\n').unwrap() + 1;
    let mut cuts = vec![full.len() / 2];
    cuts.extend(last_line..full.trim_end_matches('\n').len());
    for cut in cuts {
        let half = sandbox.root().join(format!("half-{cut}.sh"));
        write_file(&half, &full[..cut]);

        let _ = Sandbox::run_command(sandbox.command("sh", &half, &["--uninstall"]));

        assert!(
            sandbox.herdr_calls().is_empty(),
            "cut at {cut} ran: {:?}",
            &full[last_line..cut]
        );
        sandbox.assert_nothing_installed();
    }
}

fn publish_tarball(sandbox: &Sandbox, tag: &str, cwd: &Path, members: &[&str], absolute: bool) {
    let mut cmd = Command::new("tar");
    cmd.current_dir(cwd)
        .arg(if absolute { "-czPf" } else { "-czf" })
        .arg(sandbox.archive(tag))
        .args(members);
    run_checked(&mut cmd);
    sandbox.write_checksum(tag);
}

#[test]
fn an_archive_with_a_parent_path_is_refused() {
    let sandbox = Sandbox::new("dotdot");
    let tag = "v0.2.0";
    let top = Sandbox::top(tag);
    let build = sandbox.plugin_tree(tag, &top);
    write_file(&build.join("x"), "escaped\n");
    let inner = build.join("inner");
    fs::create_dir_all(&inner).unwrap();
    fs::rename(build.join(&top), inner.join(&top)).unwrap();
    publish_tarball(&sandbox, tag, &inner, &[&top, "../x"], true);

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(run.stderr().contains("../x"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
    assert!(!sandbox.root().join("data").join("x").exists());
}

#[test]
fn an_archive_with_a_second_top_folder_is_refused() {
    let sandbox = Sandbox::new("two-tops");
    let tag = "v0.2.0";
    let top = Sandbox::top(tag);
    let build = sandbox.plugin_tree(tag, &top);
    write_file(&build.join("extra/run.sh"), "echo hi\n");
    publish_tarball(&sandbox, tag, &build, &[&top, "extra"], false);

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(run.stderr().contains("extra"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
}

#[test]
fn an_archive_with_a_symbolic_link_is_refused() {
    let sandbox = Sandbox::new("symlink");
    let tag = "v0.2.0";
    let top = Sandbox::top(tag);
    let build = sandbox.plugin_tree(tag, &top);
    std::os::unix::fs::symlink(sandbox.home(), build.join(&top).join("home")).unwrap();
    publish_tarball(&sandbox, tag, &build, &[&top], false);

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr().contains("not a file or a folder"),
        "{}",
        run.stderr()
    );
    sandbox.assert_nothing_installed();
    assert!(!sandbox.home().join("codemap").exists());
}

#[test]
fn an_archive_without_the_binary_is_refused() {
    let sandbox = Sandbox::new("no-binary");
    let tag = "v0.2.0";
    let top = Sandbox::top(tag);
    let build = sandbox.plugin_tree(tag, &top);
    fs::remove_file(build.join(&top).join("target/release/codemap")).unwrap();
    publish_tarball(&sandbox, tag, &build, &[&top], false);

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(
        run.stderr().contains("target/release/codemap"),
        "{}",
        run.stderr()
    );
    sandbox.assert_nothing_installed();
}

#[test]
fn help_prints_the_usage_and_changes_nothing() {
    let sandbox = Sandbox::new("help");
    let run = sandbox.run(&["--help"]);
    run.assert_ok();
    let out = run.stdout();
    for flag in ["--version", "--dir", "--keys", "--force", "--uninstall"] {
        assert!(out.contains(flag), "{out}");
    }
    assert!(sandbox.herdr_calls().is_empty());

    let run = sandbox.run(&["--bogus"]);
    run.assert_failed();
    assert!(run.stderr().contains("--bogus"), "{}", run.stderr());
}

fn run_from_pipe(sandbox: &Sandbox, script_text: &str, args: &[&str]) -> Run {
    let mut cmd = sandbox.command("sh", Path::new("-s"), &["--"]);
    cmd.args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().expect("sh runs");
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), script_text.as_bytes()).unwrap();
    Run {
        out: child.wait_with_output().unwrap(),
    }
}

#[test]
fn the_script_runs_from_a_pipe_with_flags() {
    let sandbox = Sandbox::new("pipe");
    sandbox.publish("v0.2.0");

    run_from_pipe(&sandbox, &read(&script()), &["--keys"]).assert_ok();

    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(sandbox.version_dir("v0.2.0"))
    );
    assert_eq!(key_commands(&sandbox.config()).len(), 4);
}

#[test]
fn a_download_cut_short_in_a_pipe_does_nothing() {
    let sandbox = Sandbox::new("pipe-cut");
    sandbox.publish("v0.2.0");
    let full = read(&script());

    let _ = run_from_pipe(&sandbox, &full[..full.len() * 2 / 3], &[]);

    assert!(sandbox.herdr_calls().is_empty());
    sandbox.assert_nothing_installed();
}

#[test]
fn the_script_runs_under_dash() {
    let Some(dash) = ["/bin/dash", "/usr/bin/dash"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
    else {
        return;
    };
    let sandbox = Sandbox::new("dash");
    sandbox.publish("v0.1.0");
    Sandbox::run_command(sandbox.command(dash, &script(), &[])).assert_ok();
    sandbox.publish("v0.2.0");
    Sandbox::run_command(sandbox.command(dash, &script(), &["--keys"])).assert_ok();
    assert_eq!(
        sandbox.installed().map(|(_, root)| root),
        Some(sandbox.version_dir("v0.2.0"))
    );
    assert_eq!(key_commands(&sandbox.config()).len(), 4);
    Sandbox::run_command(sandbox.command(dash, &script(), &["--uninstall"])).assert_ok();
    assert!(!sandbox.install_root().exists());
}

fn version_one_manifest() -> String {
    let mut manifest =
        String::from("id = \"dev.codemap\"\nname = \"codeMap\"\nmin_herdr_version = \"0.9.0\"\n");
    for action in ["open", "flow", "changes", "history"] {
        manifest.push_str(&format!(
            "\n[[actions]]\nid = \"{action}\"\ntitle = \"codeMap {action}\"\ncommand = [\"target/release/codemap\", \"{action}\"]\n"
        ));
    }
    manifest.push_str("\n[[panes]]\nid = \"ui\"\ncommand = [\"target/release/codemap\", \"ui\"]\n");
    manifest
}

#[test]
fn only_actions_the_release_declares_get_a_binding() {
    let sandbox = Sandbox::new("declared-actions");
    sandbox.publish_with_manifest("v0.1.0", &version_one_manifest());

    let run = sandbox.run(&[]);
    run.assert_ok();
    let out = run.stdout();
    assert_eq!(out.matches("[[keys.command]]").count(), 1, "{out}");
    assert!(out.contains("command = \"dev.codemap.open\""), "{out}");
    assert!(
        out.contains("dev.codemap.files dev.codemap.customisations dev.codemap.git"),
        "{out}"
    );

    sandbox.run(&["--keys"]).assert_ok();
    assert_eq!(
        key_commands(&sandbox.config()),
        vec![("ctrl+alt+m".to_string(), "dev.codemap.open".to_string())]
    );
}

#[test]
fn uninstall_keeps_files_it_did_not_create_in_a_chosen_folder() {
    let sandbox = Sandbox::new("uninstall-shared");
    sandbox.publish("v0.2.0");
    let shared = sandbox.home().join("bin");
    fs::create_dir_all(&shared).unwrap();
    let dir = shared.display().to_string();

    sandbox.run(&["--dir", &dir]).assert_ok();
    write_file(&shared.join("mytool"), "mine\n");
    let run = sandbox.run(&["--uninstall", "--dir", &dir]);
    run.assert_ok();

    assert_eq!(read(&shared.join("mytool")), "mine\n");
    let left: Vec<String> = fs::read_dir(&shared)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["mytool".to_string()]);
    assert!(
        run.stdout().contains("holds other files"),
        "{}",
        run.stdout()
    );
}

#[test]
fn uninstall_of_an_otherwise_empty_chosen_folder_removes_it() {
    let sandbox = Sandbox::new("uninstall-empty");
    sandbox.publish("v0.2.0");
    let chosen = sandbox.home().join("codemap-here");
    fs::create_dir_all(&chosen).unwrap();
    let dir = chosen.display().to_string();

    sandbox.run(&["--dir", &dir]).assert_ok();
    sandbox.run(&["--uninstall", "--dir", &dir]).assert_ok();

    assert!(!chosen.exists());
}

#[test]
fn a_failed_first_install_into_an_existing_folder_leaves_it_empty() {
    let sandbox = Sandbox::new("failed-existing");
    sandbox.publish("v0.2.0");
    let chosen = sandbox.home().join("bin");
    fs::create_dir_all(&chosen).unwrap();
    sandbox.flag("link-fails-for-v0.2.0");

    sandbox
        .run(&["--dir", &chosen.display().to_string()])
        .assert_failed();

    assert!(chosen.is_dir());
    assert_eq!(fs::read_dir(&chosen).unwrap().count(), 0);
    assert_eq!(sandbox.installed(), None);
}

#[test]
fn a_dangling_symlink_as_the_folder_is_refused_and_kept() {
    let sandbox = Sandbox::new("dangling");
    sandbox.publish("v0.2.0");
    let link = sandbox.home().join("codemap-link");
    std::os::unix::fs::symlink(sandbox.root().join("nowhere"), &link).unwrap();

    let run = sandbox.run(&["--dir", &link.display().to_string()]);
    run.assert_failed();

    assert!(
        fs::symlink_metadata(&link).is_ok(),
        "the symlink was removed"
    );
    assert!(sandbox.mutating_calls().is_empty());
}

#[test]
fn unusable_folders_are_refused_with_a_reason() {
    let sandbox = Sandbox::new("bad-dirs");
    sandbox.publish("v0.2.0");
    let home = sandbox.home().display().to_string();
    let home_slash = format!("{home}/");
    for (dir, reason) in [
        ("/", "refusing to install into /"),
        ("//", "refusing to install into /"),
        (home.as_str(), "home directory"),
        (home_slash.as_str(), "home directory"),
        ("relative/codemap", "absolute path"),
    ] {
        let run = sandbox.run(&["--dir", dir]);
        run.assert_failed();
        assert!(run.stderr().contains(reason), "{dir}: {}", run.stderr());
        let run = sandbox.run(&["--uninstall", "--dir", dir]);
        run.assert_failed();
    }
    assert!(sandbox.mutating_calls().is_empty());
    assert!(fs::read_dir(sandbox.home()).unwrap().next().is_none());
}

#[test]
fn uninstall_takes_no_install_options() {
    let sandbox = Sandbox::new("uninstall-options");
    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    for extra in [&["--keys"][..], &["--force"], &["--version", "v0.2.0"]] {
        let mut args = vec!["--uninstall"];
        args.extend_from_slice(extra);
        let run = sandbox.run(&args);
        run.assert_failed();
        assert!(run.stderr().contains("--uninstall"), "{}", run.stderr());
    }
    assert!(sandbox.version_dir("v0.2.0").is_dir());
    assert_eq!(sandbox.mutating_calls().len(), 1);
}

#[test]
fn a_failed_unlink_during_uninstall_removes_nothing() {
    let sandbox = Sandbox::new("unlink-fails");
    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    sandbox.flag("unlink-fails");

    let run = sandbox.run(&["--uninstall"]);
    run.assert_failed();

    assert!(
        run.stderr().contains("server_not_running"),
        "{}",
        run.stderr()
    );
    assert!(sandbox.version_dir("v0.2.0").is_dir());
    assert!(sandbox.installed().is_some());
}

#[test]
fn an_update_leaves_the_staging_folder_of_another_run_alone() {
    let sandbox = Sandbox::new("other-staging");
    sandbox.publish("v0.1.0");
    sandbox.run(&[]).assert_ok();
    let other = sandbox.install_root().join(".staging-1");
    write_file(&other.join("partial"), "x\n");

    sandbox.publish("v0.2.0");
    sandbox.run(&[]).assert_ok();
    assert!(other.join("partial").is_file());

    sandbox.run(&["--uninstall"]).assert_ok();
    assert!(!sandbox.install_root().exists());
}

#[test]
fn interrupting_the_relink_cannot_leave_codemap_unlinked() {
    for (step, previous) in [("link", "local"), ("uninstall", "github")] {
        let sandbox = Sandbox::new(&format!("interrupt-{step}"));
        sandbox.publish("v0.1.0");
        sandbox.run(&[]).assert_ok();
        if previous == "github" {
            sandbox.set_installed("github", &sandbox.root().join("managed"));
        }
        sandbox.publish("v0.2.0");
        sandbox.flag(&format!("signal-parent-on-{step}"));

        let run = sandbox.run(&["--force"]);
        run.assert_ok();

        let linked = sandbox.version_dir("v0.2.0");
        assert_eq!(
            sandbox.installed(),
            Some(("local".to_string(), linked.clone())),
            "{step}"
        );
        assert!(linked.join("herdr-plugin.toml").is_file(), "{step}");
    }
}

#[test]
fn an_unrecognised_plugin_listing_is_refused_even_with_force() {
    let other = r#"{"plugin_id":"dev.panemorph","plugin_root":"/p","source":{"kind":"local"}}"#;
    let ours = r#"{"plugin_id":"dev.codemap","plugin_root":"/c","source":{"kind":"local"}}"#;
    let two = format!(
        r#"{{"id":"cli:plugin","result":{{"plugins":[{ours},{other}],"type":"plugin_list"}}}}"#
    );
    for listing in [
        two.as_str(),
        r#"{"id":"cli:plugin","result":{"type":"plugin_list"}}"#,
        r#"{"error":{"code":"server_unavailable"}}"#,
        "",
    ] {
        let sandbox = Sandbox::new("listing");
        sandbox.publish("v0.2.0");
        sandbox.set_list_output(listing);
        for args in [&[][..], &["--force"]] {
            let run = sandbox.run(args);
            run.assert_failed();
            assert!(
                run.stderr().contains("cannot read"),
                "{listing}: {}",
                run.stderr()
            );
        }
        sandbox.assert_nothing_installed();
    }
}

#[test]
fn an_empty_or_malformed_checksum_file_installs_nothing() {
    let short = format!("{}  x\n", "a".repeat(63));
    for content in ["", "not-a-sum  file\n", short.as_str()] {
        let sandbox = Sandbox::new("bad-sum");
        sandbox.publish("v0.2.0");
        let archive = sandbox.archive("v0.2.0");
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        write_file(&archive.with_file_name(format!("{name}.sha256")), content);

        let run = sandbox.run(&[]);
        run.assert_failed();
        assert!(
            run.stderr().contains("does not hold a SHA-256 sum"),
            "{content:?}: {}",
            run.stderr()
        );
        sandbox.assert_nothing_installed();
    }
}

#[test]
fn a_manifest_for_another_plugin_is_refused() {
    let sandbox = Sandbox::new("other-id");
    sandbox.publish_with_manifest(
        "v0.2.0",
        &read(&repository_manifest()).replace("id = \"dev.codemap\"", "id = \"dev.other\""),
    );

    let run = sandbox.run(&[]);
    run.assert_failed();
    assert!(run.stderr().contains("dev.other"), "{}", run.stderr());
    sandbox.assert_nothing_installed();
}

#[test]
fn keys_leave_a_read_only_config_unchanged() {
    for shell in ["sh", "/bin/dash", "/usr/bin/dash"] {
        if shell != "sh" && !Path::new(shell).is_file() {
            continue;
        }
        let sandbox = Sandbox::new("keys-read-only");
        sandbox.publish("v0.2.0");
        let original = "[ui]\nsidebar_width = 30\n";
        write_file(&sandbox.config(), original);
        fs::set_permissions(sandbox.config(), fs::Permissions::from_mode(0o444)).unwrap();

        let run = Sandbox::run_command(sandbox.command(shell, &script(), &["--keys"]));
        run.assert_failed();

        assert!(
            run.stderr().contains("not changed"),
            "{shell}: {}",
            run.stderr()
        );
        assert!(!run.stdout().contains("Added"), "{shell}: {}", run.stdout());
        assert_eq!(read(&sandbox.config()), original);
        assert!(backups(&sandbox).is_empty(), "{shell}");
    }
}

#[test]
fn keys_append_cleanly_to_a_config_without_a_final_newline() {
    let sandbox = Sandbox::new("keys-no-newline");
    sandbox.publish("v0.2.0");
    write_file(&sandbox.config(), "[ui]\nsidebar_width = 30");

    sandbox.run(&["--keys"]).assert_ok();

    let config = read(&sandbox.config());
    assert!(
        config.starts_with("[ui]\nsidebar_width = 30\n\n[[keys.command]]"),
        "{config}"
    );
    assert_eq!(key_commands(&sandbox.config()).len(), 4);
}

#[test]
fn the_script_has_no_comments() {
    let text = read(&script());
    let comments: Vec<String> = text
        .lines()
        .enumerate()
        .skip(1)
        .filter(|(_, line)| {
            let trimmed = line.trim_start();
            trimmed.starts_with('#') || line.contains(" # ") || line.ends_with(" #")
        })
        .map(|(number, line)| format!("install.sh:{}: {line}", number + 1))
        .collect();
    assert!(text.starts_with("#!/bin/sh\n"));
    assert!(
        comments.is_empty(),
        "Comments are banned in code (CLAUDE.md):\n{}",
        comments.join("\n")
    );
}
