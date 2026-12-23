//! Project kind detection from a list of file names and a few file texts.
//! Pure logic: no GTK, no network, no filesystem access.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub kinds: Vec<&'static str>,
    pub name: Option<String>,
    pub build: Option<String>,
    pub test: Option<String>,
    pub run: Option<String>,
    pub branch: Option<String>,
}

#[allow(dead_code)]
pub fn wanted_files() -> Vec<&'static str> {
    vec![
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "go.mod",
        "Makefile",
        ".git/HEAD",
    ]
}

#[allow(dead_code)]
pub fn scan(names: &[&str], texts: &[(&str, &str)]) -> Project {
    let is_rust = has(names, "Cargo.toml");
    let is_node = has(names, "package.json");
    let is_python = has(names, "pyproject.toml")
        || has(names, "setup.py")
        || has(names, "requirements.txt");
    let is_go = has(names, "go.mod");
    let is_make = has(names, "Makefile") || has(names, "makefile") || has(names, "GNUmakefile");
    let is_cmake = has(names, "CMakeLists.txt");
    let is_docker = has(names, "Dockerfile")
        || has(names, "compose.yaml")
        || has(names, "compose.yml")
        || has(names, "docker-compose.yml");
    let is_maven = has(names, "pom.xml");
    let is_gradle = has(names, "build.gradle") || has(names, "build.gradle.kts");
    let is_ruby = has(names, "Gemfile");
    let is_dotnet = names.iter().any(|n| {
        let l = n.to_ascii_lowercase();
        l.ends_with(".csproj") || l.ends_with(".sln")
    });
    let is_deno = has(names, "deno.json");
    let is_git = has(names, ".git");

    let mut kinds: Vec<&'static str> = Vec::new();
    if is_rust {
        kinds.push("rust");
    }
    if is_node {
        kinds.push("node");
    }
    if is_python {
        kinds.push("python");
    }
    if is_go {
        kinds.push("go");
    }
    if is_make {
        kinds.push("make");
    }
    if is_cmake {
        kinds.push("cmake");
    }
    if is_docker {
        kinds.push("docker");
    }
    if is_maven {
        kinds.push("java-maven");
    }
    if is_gradle {
        kinds.push("java-gradle");
    }
    if is_ruby {
        kinds.push("ruby");
    }
    if is_dotnet {
        kinds.push("dotnet");
    }
    if is_deno {
        kinds.push("deno");
    }
    if is_git {
        kinds.push("git");
    }

    let mut names_found: Vec<Option<String>> = Vec::new();
    let mut cmds: Vec<(Option<String>, Option<String>, Option<String>)> = Vec::new();

    if is_rust {
        let (n, b, t, r) = rust_info(texts);
        names_found.push(n);
        cmds.push((b, t, r));
    }
    if is_node {
        let (n, b, t, r) = node_info(names, texts);
        names_found.push(n);
        cmds.push((b, t, r));
    }
    if is_python {
        let (n, t) = python_info(names, texts);
        names_found.push(n);
        cmds.push((None, t, None));
    }
    if is_go {
        let (n, b, t) = go_info(texts);
        names_found.push(n);
        cmds.push((b, t, None));
    }
    if is_make {
        let (b, t, r) = make_info(names, texts);
        names_found.push(None);
        cmds.push((b, t, r));
    }
    if is_cmake {
        let (b, t) = cmake_info();
        names_found.push(None);
        cmds.push((b, t, None));
    }
    if is_docker {
        let (b, r) = docker_info(names);
        names_found.push(None);
        cmds.push((b, None, r));
    }
    if is_maven {
        let (b, t) = maven_info();
        names_found.push(None);
        cmds.push((b, t, None));
    }
    if is_gradle {
        let (b, t) = gradle_info(names);
        names_found.push(None);
        cmds.push((b, t, None));
    }
    if is_ruby {
        let (b, t) = ruby_info();
        names_found.push(None);
        cmds.push((b, t, None));
    }
    if is_dotnet {
        let (b, t, r) = dotnet_info();
        names_found.push(None);
        cmds.push((b, t, r));
    }
    if is_deno {
        let (b, t) = deno_info();
        names_found.push(None);
        cmds.push((b, t, None));
    }

    let name = names_found.into_iter().flatten().next();
    let branch = if is_git { git_info(texts) } else { None };

    let make_cmds = if is_make {
        cmds.iter().find(|(b, t, r)| {
            b.as_deref() == Some("make")
                || t.as_deref() == Some("make test")
                || r.as_deref() == Some("make run")
        })
    } else {
        None
    };

    let make_build = make_cmds.and_then(|(b, _, _)| b.clone());
    let make_test = make_cmds.and_then(|(_, t, _)| t.clone());
    let make_run = make_cmds.and_then(|(_, _, r)| r.clone());

    let build = make_build.or_else(|| cmds.iter().find_map(|(b, _, _)| b.clone()));
    let test = make_test.or_else(|| cmds.iter().find_map(|(_, t, _)| t.clone()));
    let run = make_run.or_else(|| cmds.iter().find_map(|(_, _, r)| r.clone()));

    Project {
        kinds,
        name,
        build,
        test,
        run,
        branch,
    }
}

#[allow(dead_code)]
pub fn summary(p: &Project) -> String {
    if p.kinds.is_empty()
        && p.name.is_none()
        && p.build.is_none()
        && p.test.is_none()
        && p.run.is_none()
        && p.branch.is_none()
    {
        return String::new();
    }
    let mut s = String::new();
    let shown: Vec<&str> = p
        .kinds
        .iter()
        .copied()
        .filter(|k| *k != "git")
        .collect();
    if !shown.is_empty() {
        s.push_str(&shown.join("+"));
        s.push_str(" project");
    } else {
        s.push_str("project");
    }
    if let Some(n) = &p.name {
        s.push(' ');
        s.push_str(n);
    }
    if let Some(b) = &p.branch {
        s.push_str(" (git: ");
        s.push_str(b);
        s.push(')');
    }
    if let Some(b) = &p.build {
        s.push_str("; build: ");
        s.push_str(b);
    }
    if let Some(t) = &p.test {
        s.push_str("; test: ");
        s.push_str(t);
    }
    if let Some(r) = &p.run {
        s.push_str("; run: ");
        s.push_str(r);
    }
    s.chars().take(120).collect()
}

fn has(names: &[&str], name: &str) -> bool {
    names.iter().any(|n| n.eq_ignore_ascii_case(name))
}

fn text_of<'a>(texts: &'a [(&str, &str)], name: &str) -> Option<&'a str> {
    texts
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, t)| *t)
}

fn valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 80
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '@' | '+' | '-'))
}

fn clean_name(s: &str) -> Option<String> {
    let t = s.trim();
    if valid_token(t) {
        Some(t.to_string())
    } else {
        None
    }
}

fn toml_table_name(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.starts_with('[') {
        if let Some(end) = t.find(']') {
            let inner = &t[1..end];
            return Some(inner.trim());
        }
    }
    None
}

fn parse_quoted(val: &str) -> Option<String> {
    let mut chars = val.chars();
    let first = chars.next()?;
    let quote = match first {
        '"' | '\'' => first,
        _ => return None,
    };
    let mut out = String::new();
    for c in chars {
        if c == quote {
            return Some(out);
        }
        out.push(c);
    }
    None
}

fn toml_string_value(line: &str) -> Option<(&str, String)> {
    let t = line.trim();
    if t.starts_with('#') {
        return None;
    }
    let eq = t.find('=')?;
    let key = t[..eq].trim();
    let key = key
        .strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
        .or_else(|| key.strip_prefix('\'').and_then(|k| k.strip_suffix('\'')))
        .unwrap_or(key);
    let val = t[eq + 1..].trim();
    let s = parse_quoted(val)?;
    Some((key, s))
}

fn cargo_name(text: &str) -> Option<String> {
    let mut table = "";
    for line in text.lines() {
        if let Some(t) = toml_table_name(line) {
            table = t;
            continue;
        }
        if table == "package" {
            if let Some((key, val)) = toml_string_value(line) {
                if key == "name" {
                    return clean_name(&val);
                }
            }
        }
    }
    None
}

fn pyproject_name(text: &str) -> Option<String> {
    let mut table = "";
    for line in text.lines() {
        if let Some(t) = toml_table_name(line) {
            table = t;
            continue;
        }
        if table == "project" {
            if let Some((key, val)) = toml_string_value(line) {
                if key == "name" {
                    return clean_name(&val);
                }
            }
        }
    }
    None
}

fn go_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("module ") {
            let path = rest.trim().trim_matches('"');
            let last = path.rsplit('/').next().unwrap_or(path);
            return clean_name(last);
        }
    }
    None
}

fn make_has_target(text: &str, target: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim();
        if t.starts_with('#') {
            return false;
        }
        match t.split_once(':') {
            Some((left, _)) => left.trim() == target,
            None => false,
        }
    })
}

fn git_branch(text: &str) -> Option<String> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix("ref: refs/heads/") {
        return clean_name(rest.trim());
    }
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_hexdigit()) {
        let first7: String = t.chars().take(7).collect();
        return clean_name(&first7);
    }
    None
}

fn rust_info(texts: &[(&str, &str)]) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    let name = text_of(texts, "Cargo.toml").and_then(cargo_name);
    (
        name,
        Some("cargo build".to_string()),
        Some("cargo test".to_string()),
        Some("cargo run".to_string()),
    )
}

fn node_info(
    names: &[&str],
    texts: &[(&str, &str)],
) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
    let tool = if has(names, "pnpm-lock.yaml") {
        "pnpm"
    } else if has(names, "yarn.lock") {
        "yarn"
    } else if has(names, "bun.lockb") || has(names, "bun.lock") {
        "bun"
    } else {
        "npm"
    };
    let mut name = None;
    let mut build = None;
    let mut test = None;
    let mut run = None;
    if let Some(text) = text_of(texts, "package.json") {
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            if let Some(n) = v.get("name").and_then(|n| n.as_str()) {
                name = clean_name(n);
            }
            if let Some(scripts) = v.get("scripts").and_then(|s| s.as_object()) {
                if scripts.contains_key("build") {
                    build = Some(format!("{} run build", tool));
                }
                if scripts.contains_key("test") {
                    test = Some(format!("{} test", tool));
                }
                if scripts.contains_key("start") {
                    run = Some(format!("{} start", tool));
                } else if scripts.contains_key("dev") {
                    run = Some(format!("{} run dev", tool));
                }
            }
        }
    }
    (name, build, test, run)
}

fn python_info(names: &[&str], texts: &[(&str, &str)]) -> (Option<String>, Option<String>) {
    let name = text_of(texts, "pyproject.toml").and_then(pyproject_name);
    let has_tests = has(names, "tests")
        || has(names, "pytest.ini")
        || text_of(texts, "pyproject.toml")
            .map(|t| t.contains("[tool.pytest"))
            .unwrap_or(false);
    let test = if has_tests {
        if has(names, "uv.lock") {
            Some("uv run pytest".to_string())
        } else {
            Some("pytest".to_string())
        }
    } else {
        None
    };
    (name, test)
}

fn go_info(texts: &[(&str, &str)]) -> (Option<String>, Option<String>, Option<String>) {
    let name = text_of(texts, "go.mod").and_then(go_name);
    (
        name,
        Some("go build ./...".to_string()),
        Some("go test ./...".to_string()),
    )
}

fn make_info(names: &[&str], texts: &[(&str, &str)]) -> (Option<String>, Option<String>, Option<String>) {
    let makefile = ["Makefile", "makefile", "GNUmakefile"]
        .iter()
        .find(|n| has(names, n))
        .copied();
    let text = makefile.and_then(|n| text_of(texts, n)).unwrap_or("");
    let build = Some("make".to_string());
    let test = if make_has_target(text, "test") {
        Some("make test".to_string())
    } else {
        None
    };
    let run = if make_has_target(text, "run") {
        Some("make run".to_string())
    } else {
        None
    };
    (build, test, run)
}

fn cmake_info() -> (Option<String>, Option<String>) {
    (
        Some("cmake -B build && cmake --build build".to_string()),
        None,
    )
}

fn docker_info(names: &[&str]) -> (Option<String>, Option<String>) {
    let run = if has(names, "compose.yaml")
        || has(names, "compose.yml")
        || has(names, "docker-compose.yml")
    {
        Some("docker compose up".to_string())
    } else {
        None
    };
    (None, run)
}

fn maven_info() -> (Option<String>, Option<String>) {
    (
        Some("mvn package".to_string()),
        Some("mvn test".to_string()),
    )
}

fn gradle_info(names: &[&str]) -> (Option<String>, Option<String>) {
    let tool = if has(names, "gradlew") {
        "./gradlew"
    } else {
        "gradle"
    };
    (
        Some(format!("{} build", tool)),
        Some(format!("{} test", tool)),
    )
}

fn ruby_info() -> (Option<String>, Option<String>) {
    (None, Some("bundle exec rake test".to_string()))
}

fn dotnet_info() -> (Option<String>, Option<String>, Option<String>) {
    (
        Some("dotnet build".to_string()),
        Some("dotnet test".to_string()),
        Some("dotnet run".to_string()),
    )
}

fn deno_info() -> (Option<String>, Option<String>) {
    (None, Some("deno test".to_string()))
}

fn git_info(texts: &[(&str, &str)]) -> Option<String> {
    text_of(texts, ".git/HEAD").and_then(git_branch)
}

#[cfg(test)]
mod tests {
    use super::*;

    // review-fix: quoted TOML keys are never matched, name lost
    #[test]
    fn quoted_toml_key() {
        let p = scan(
            &["Cargo.toml"],
            &[("Cargo.toml", "[package]\n\"name\" = \"x\"\n")],
        );
        assert_eq!(p.name.as_deref(), Some("x"));
    }

    #[test]
    fn rust_project() {
        let p = scan(
            &["Cargo.toml"],
            &[("Cargo.toml", "[package]\nname = \"vaanam-rs\"\n")],
        );
        assert_eq!(p.kinds, vec!["rust"]);
        assert_eq!(p.name.as_deref(), Some("vaanam-rs"));
        assert_eq!(p.build.as_deref(), Some("cargo build"));
        assert_eq!(p.test.as_deref(), Some("cargo test"));
        assert_eq!(p.run.as_deref(), Some("cargo run"));
    }

    #[test]
    fn cargo_name_only_in_dependencies() {
        let p = scan(
            &["Cargo.toml"],
            &[("Cargo.toml", "[dependencies]\nname = \"wrong\"\n")],
        );
        assert_eq!(p.name, None);
    }

    #[test]
    fn node_npm() {
        let p = scan(
            &["package.json"],
            &[(
                "package.json",
                r#"{"name":"web","scripts":{"build":"x","test":"y","start":"z"}}"#,
            )],
        );
        assert_eq!(p.kinds, vec!["node"]);
        assert_eq!(p.name.as_deref(), Some("web"));
        assert_eq!(p.build.as_deref(), Some("npm run build"));
        assert_eq!(p.test.as_deref(), Some("npm test"));
        assert_eq!(p.run.as_deref(), Some("npm start"));
    }

    #[test]
    fn node_dev_script() {
        let p = scan(
            &["package.json"],
            &[("package.json", r#"{"scripts":{"dev":"vite"}}"#)],
        );
        assert_eq!(p.run.as_deref(), Some("npm run dev"));
    }

    #[test]
    fn node_pnpm() {
        let p = scan(
            &["package.json", "pnpm-lock.yaml"],
            &[("package.json", r#"{"scripts":{"build":"b"}}"#)],
        );
        assert_eq!(p.build.as_deref(), Some("pnpm run build"));
    }

    #[test]
    fn node_yarn() {
        let p = scan(
            &["package.json", "yarn.lock"],
            &[("package.json", r#"{"scripts":{"test":"t"}}"#)],
        );
        assert_eq!(p.test.as_deref(), Some("yarn test"));
    }

    #[test]
    fn node_bun_lockb() {
        let p = scan(
            &["package.json", "bun.lockb"],
            &[("package.json", r#"{"scripts":{"start":"s"}}"#)],
        );
        assert_eq!(p.run.as_deref(), Some("bun start"));
    }

    #[test]
    fn node_bun_lock() {
        let p = scan(
            &["package.json", "bun.lock"],
            &[("package.json", r#"{"scripts":{"dev":"d"}}"#)],
        );
        assert_eq!(p.run.as_deref(), Some("bun run dev"));
    }

    #[test]
    fn node_bad_json() {
        let p = scan(&["package.json"], &[("package.json", "{not json")]);
        assert_eq!(p.kinds, vec!["node"]);
        assert_eq!(p.name, None);
        assert_eq!(p.build, None);
        assert_eq!(p.test, None);
        assert_eq!(p.run, None);
    }

    #[test]
    fn python_pytest_folder() {
        let p = scan(&["pyproject.toml", "tests"], &[]);
        assert_eq!(p.kinds, vec!["python"]);
        assert_eq!(p.test.as_deref(), Some("pytest"));
    }

    #[test]
    fn python_pytest_ini() {
        let p = scan(&["setup.py", "pytest.ini"], &[]);
        assert_eq!(p.test.as_deref(), Some("pytest"));
    }

    #[test]
    fn python_tool_pytest() {
        let p = scan(
            &["pyproject.toml"],
            &[("pyproject.toml", "[tool.pytest.ini_options]\n")],
        );
        assert_eq!(p.test.as_deref(), Some("pytest"));
    }

    #[test]
    fn python_uv_lock() {
        let p = scan(&["pyproject.toml", "tests", "uv.lock"], &[]);
        assert_eq!(p.test.as_deref(), Some("uv run pytest"));
    }

    #[test]
    fn python_no_pytest() {
        let p = scan(&["requirements.txt"], &[]);
        assert_eq!(p.kinds, vec!["python"]);
        assert_eq!(p.test, None);
    }

    #[test]
    fn python_project_name() {
        let p = scan(
            &["pyproject.toml"],
            &[("pyproject.toml", "[project]\nname = \"mytool\"\n")],
        );
        assert_eq!(p.name.as_deref(), Some("mytool"));
    }

    #[test]
    fn go_project() {
        let p = scan(
            &["go.mod"],
            &[("go.mod", "module example.com/team/svc\n\ngo 1.22\n")],
        );
        assert_eq!(p.kinds, vec!["go"]);
        assert_eq!(p.name.as_deref(), Some("svc"));
        assert_eq!(p.build.as_deref(), Some("go build ./..."));
        assert_eq!(p.test.as_deref(), Some("go test ./..."));
    }

    #[test]
    fn make_targets() {
        let p = scan(
            &["Makefile"],
            &[("Makefile", "test:\n\techo t\nrun:\n\techo r\n")],
        );
        assert_eq!(p.kinds, vec!["make"]);
        assert_eq!(p.build.as_deref(), Some("make"));
        assert_eq!(p.test.as_deref(), Some("make test"));
        assert_eq!(p.run.as_deref(), Some("make run"));
    }

    #[test]
    fn make_wins_over_rust() {
        let p = scan(
            &["Cargo.toml", "Makefile"],
            &[
                ("Cargo.toml", "[package]\nname = \"x\"\n"),
                ("Makefile", "test:\n\techo t\n"),
            ],
        );
        assert_eq!(p.kinds, vec!["rust", "make"]);
        assert_eq!(p.build.as_deref(), Some("make"));
        assert_eq!(p.test.as_deref(), Some("make test"));
        assert_eq!(p.run.as_deref(), Some("cargo run"));
    }

    #[test]
    fn make_without_test_target_does_not_win() {
        let p = scan(
            &["Cargo.toml", "Makefile"],
            &[
                ("Cargo.toml", "[package]\nname = \"x\"\n"),
                ("Makefile", "all:\n\techo hi\n"),
            ],
        );
        assert_eq!(p.build.as_deref(), Some("make"));
        assert_eq!(p.test.as_deref(), Some("cargo test"));
    }

    #[test]
    fn cmake_project() {
        let p = scan(&["CMakeLists.txt"], &[]);
        assert_eq!(p.kinds, vec!["cmake"]);
        assert_eq!(
            p.build.as_deref(),
            Some("cmake -B build && cmake --build build")
        );
    }

    #[test]
    fn docker_dockerfile_only() {
        let p = scan(&["Dockerfile"], &[]);
        assert_eq!(p.kinds, vec!["docker"]);
        assert_eq!(p.run, None);
    }

    #[test]
    fn docker_compose() {
        let p = scan(&["compose.yaml"], &[]);
        assert_eq!(p.run.as_deref(), Some("docker compose up"));
    }

    #[test]
    fn java_maven() {
        let p = scan(&["pom.xml"], &[]);
        assert_eq!(p.kinds, vec!["java-maven"]);
        assert_eq!(p.build.as_deref(), Some("mvn package"));
        assert_eq!(p.test.as_deref(), Some("mvn test"));
    }

    #[test]
    fn java_gradle_with_wrapper() {
        let p = scan(&["build.gradle", "gradlew"], &[]);
        assert_eq!(p.kinds, vec!["java-gradle"]);
        assert_eq!(p.build.as_deref(), Some("./gradlew build"));
        assert_eq!(p.test.as_deref(), Some("./gradlew test"));
    }

    #[test]
    fn java_gradle_without_wrapper() {
        let p = scan(&["build.gradle.kts"], &[]);
        assert_eq!(p.build.as_deref(), Some("gradle build"));
        assert_eq!(p.test.as_deref(), Some("gradle test"));
    }

    #[test]
    fn ruby_project() {
        let p = scan(&["Gemfile"], &[]);
        assert_eq!(p.kinds, vec!["ruby"]);
        assert_eq!(p.test.as_deref(), Some("bundle exec rake test"));
    }

    #[test]
    fn dotnet_project() {
        let p = scan(&["App.csproj"], &[]);
        assert_eq!(p.kinds, vec!["dotnet"]);
        assert_eq!(p.build.as_deref(), Some("dotnet build"));
        assert_eq!(p.test.as_deref(), Some("dotnet test"));
        assert_eq!(p.run.as_deref(), Some("dotnet run"));
    }

    #[test]
    fn deno_project() {
        let p = scan(&["deno.json"], &[]);
        assert_eq!(p.kinds, vec!["deno"]);
        assert_eq!(p.test.as_deref(), Some("deno test"));
    }

    #[test]
    fn git_branch_ref() {
        let p = scan(
            &[".git"],
            &[(".git/HEAD", "ref: refs/heads/main\n")],
        );
        assert_eq!(p.kinds, vec!["git"]);
        assert_eq!(p.branch.as_deref(), Some("main"));
    }

    #[test]
    fn git_branch_hash() {
        let p = scan(
            &[".git"],
            &[(".git/HEAD", "0123456789abcdef\n")],
        );
        assert_eq!(p.branch.as_deref(), Some("0123456"));
    }

    #[test]
    fn hostile_name_dropped() {
        let p = scan(
            &["Cargo.toml"],
            &[("Cargo.toml", "[package]\nname = \"x\\\"; rm -rf ~\"\n")],
        );
        assert_eq!(p.name, None);
    }

    #[test]
    fn summary_example() {
        let p = scan(
            &["Cargo.toml", ".git"],
            &[
                ("Cargo.toml", "[package]\nname = \"vaanam-rs\"\n"),
                (".git/HEAD", "ref: refs/heads/main\n"),
            ],
        );
        let s = summary(&p);
        assert_eq!(
            s,
            "rust project vaanam-rs (git: main); build: cargo build; test: cargo test; run: cargo run"
        );
    }

    #[test]
    fn summary_empty() {
        let p = scan(&[], &[]);
        assert_eq!(summary(&p), "");
    }

    #[test]
    fn summary_length_limit() {
        let long = "a".repeat(80);
        let p = Project {
            kinds: vec!["rust"],
            name: Some(long.clone()),
            build: Some("cargo build".to_string()),
            test: Some("cargo test".to_string()),
            run: Some("cargo run".to_string()),
            branch: Some(long),
        };
        let s = summary(&p);
        assert!(s.chars().count() <= 120);
    }

    #[test]
    fn non_ascii_safe() {
        let p = scan(
            &["Cargo.toml", "package.json"],
            &[
                ("Cargo.toml", "[package]\nname = \"தமிழ்\"\n"),
                ("package.json", r#"{"name":"emoji😀"}"#),
            ],
        );
        assert_eq!(p.kinds, vec!["rust", "node"]);
        assert_eq!(p.name, None);
    }

    #[test]
    fn wanted_files_list() {
        let w = wanted_files();
        assert!(w.contains(&"Cargo.toml"));
        assert!(w.contains(&"package.json"));
        assert!(w.contains(&"pyproject.toml"));
        assert!(w.contains(&"go.mod"));
        assert!(w.contains(&"Makefile"));
        assert!(w.contains(&".git/HEAD"));
    }

    #[test]
    fn case_insensitive_rust() {
        let p = scan(
            &["cargo.toml"],
            &[("cargo.toml", "[package]\nname = \"x\"\n")],
        );
        assert_eq!(p.kinds, vec!["rust"]);
        assert_eq!(p.name.as_deref(), Some("x"));
    }

    #[test]
    fn case_insensitive_node() {
        let p = scan(
            &["Package.json"],
            &[("Package.json", r#"{"name":"web"}"#)],
        );
        assert_eq!(p.kinds, vec!["node"]);
        assert_eq!(p.name.as_deref(), Some("web"));
    }

    #[test]
    fn case_insensitive_docker() {
        let p = scan(&["dockerfile"], &[]);
        assert_eq!(p.kinds, vec!["docker"]);
    }

    #[test]
    fn case_insensitive_make() {
        let p = scan(&["MAKEFILE"], &[("MAKEFILE", "test:\n\techo t\n")]);
        assert_eq!(p.kinds, vec!["make"]);
        assert_eq!(p.test.as_deref(), Some("make test"));
    }

    #[test]
    fn make_target_spaced_colon() {
        let p = scan(
            &["Makefile"],
            &[("Makefile", "test :\n\techo t\nrun::\n\techo r\n")],
        );
        assert_eq!(p.test.as_deref(), Some("make test"));
        assert_eq!(p.run.as_deref(), Some("make run"));
    }
}
