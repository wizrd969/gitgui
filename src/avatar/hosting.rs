use percent_encoding::percent_decode_str;
use serde_json::Value;
use std::{
    cell::OnceCell,
    io::{Read, Write},
    process::{Command, Stdio},
    time::Instant,
};
use url::Url;

#[derive(Clone)]
pub struct Remote {
    web: Url,
    pub(super) key: u64,
}

impl Remote {
    pub fn parse(raw: &str) -> Option<Self> {
        // Git also accepts SCP-style SSH addresses such as git@forge:team/project.git.
        let parsed = if raw.contains("://") {
            Url::parse(raw).ok()?
        } else {
            let (host, path) = raw.rsplit_once(':')?;
            if host.is_empty()
                || host.contains(['/', '\\'])
                || path.is_empty()
                || host.len() == 1 && path.starts_with(['/', '\\'])
                || host.contains(':') && !host.ends_with(']')
            {
                return None;
            }
            Url::parse(&format!("ssh://{host}/{}", path.trim_start_matches('/'))).ok()?
        };
        let mut web = match parsed.scheme() {
            "http" | "https" => parsed.clone(),
            "git" | "ssh" | "git+ssh" | "ssh+git" => {
                let host = match parsed.host_str()? {
                    "ssh.github.com" => "github.com",
                    "altssh.gitlab.com" => "gitlab.com",
                    "altssh.bitbucket.org" => "bitbucket.org",
                    host => host,
                };
                // An explicit SSH port is for Git transport. The web API uses HTTPS.
                Url::parse(&format!("https://{host}{}", parsed.path())).ok()?
            }
            _ => return None,
        };
        web.set_password(None).ok()?;
        web.set_username("").ok()?;
        web.set_query(None);
        web.set_fragment(None);
        let path = web.path().trim_matches('/').trim_end_matches(".git");
        if path.split('/').count() < 2 || path.split('/').any(str::is_empty) {
            return None;
        }
        let key = super::hash(format!("{}/{}", web.origin().ascii_serialization(), path).bytes());
        Some(Self { web, key })
    }

    pub(super) fn owner(&self) -> std::borrow::Cow<'_, str> {
        let namespace = self
            .web
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .nth(1)
            .unwrap_or_default();
        percent_decode_str(namespace).decode_utf8_lossy()
    }

    fn public_host(&self, host: &str) -> bool {
        self.web.host_str() == Some(host) && self.web.port().is_none()
    }

    pub(super) fn public_api(&self) -> Option<(Forge, &'static str)> {
        match (self.web.host_str()?, self.web.port()) {
            ("github.com", None) => Some((Forge::GitHub, "https://api.github.com/")),
            ("gitlab.com", None) => Some((Forge::GitLab, "api/")),
            ("bitbucket.org", None) => {
                Some((Forge::BitbucketCloud, "https://api.bitbucket.org/2.0/"))
            }
            _ => None,
        }
    }

    fn github_email_avatar(&self, lookup: &Lookup) -> Option<Url> {
        let Lookup::Author { email, .. } = lookup else {
            return None;
        };
        if !self.public_host("github.com") {
            return None;
        }
        Url::parse_with_params(
            "https://avatars.githubusercontent.com/u/e",
            [("email", email.as_str()), ("s", "96")],
        )
        .ok()
    }

    fn discover(&self, json: &impl Fn(&Url) -> Option<Value>) -> Option<Api> {
        let path = self.web.path().trim_matches('/').trim_end_matches(".git");
        let mut base = self.web.join("/").ok()?;
        let make = |kind, api: Url, project: &str| Api {
            kind,
            api,
            project: percent_decode_str(project).decode_utf8_lossy().into_owned(),
        };
        if let Some((kind, endpoint)) = self.public_api() {
            return Some(make(kind, base.join(endpoint).ok()?, path));
        }

        // Probe the API on the clone's own host, regardless of its DNS name.
        let mut project = path;
        while let Some((prefix, rest)) = project.split_once('/') {
            if !rest.contains('/') {
                let github = base.join("api/v3/").ok()?;
                if json(&github).is_some_and(|v| v["current_user_url"].is_string()) {
                    return Some(make(Forge::GitHub, github, project));
                }
            }
            // Bitbucket HTTPS clones use [context/]scm/KEY/repo, SSH clones use KEY/repo.
            let project_path = project.strip_prefix("scm/").unwrap_or(project);
            if let Some((key, slug)) = project_path
                .split_once('/')
                .filter(|(_, s)| !s.contains('/'))
            {
                let server = make(
                    Forge::BitbucketServer,
                    base.join("rest/api/1.0/").ok()?,
                    project_path,
                );
                let repo = server.endpoint(&[
                    "projects",
                    &percent_decode_str(key).decode_utf8_lossy(),
                    "repos",
                    &percent_decode_str(slug).decode_utf8_lossy(),
                ]);
                if json(&repo)
                    .is_some_and(|v| v["slug"].is_string() && v["project"]["key"].is_string())
                {
                    return Some(server);
                }
            }
            let gitlab = make(Forge::GitLab, base.join("api/").ok()?, project);
            let probe = gitlab.graphql("fullPath");
            if json(&probe).is_some_and(|v| v.pointer("/data/project").is_some())
                || json(&gitlab.endpoint(&["v4", "projects", &gitlab.project]))
                    .is_some_and(|v| v["path_with_namespace"].is_string())
            {
                return Some(gitlab);
            }
            // Self-managed GitLab may be mounted below a path such as /gitlab/.
            base.path_segments_mut()
                .ok()?
                .pop_if_empty()
                .push(&percent_decode_str(prefix).decode_utf8_lossy())
                .push("");
            project = rest;
        }
        None
    }
}

#[derive(Clone, Copy)]
pub(super) enum Forge {
    GitHub,
    GitLab,
    BitbucketCloud,
    BitbucketServer,
}

struct Api {
    kind: Forge,
    api: Url,
    project: String,
}

pub(super) enum Lookup {
    Author {
        email: String,
        commit: Option<String>,
    },
    Owner,
}

impl Api {
    fn noreply_user(&self, email: &str) -> Option<Url> {
        let (local, domain) = email.rsplit_once('@')?;
        let host = self.api.host_str()?;
        let host = if host == "api.github.com" {
            "github.com"
        } else {
            host
        };
        if !domain.eq_ignore_ascii_case(&format!("users.noreply.{host}"))
            && !(matches!(self.kind, Forge::GitLab)
                && domain.eq_ignore_ascii_case(&format!("noreply.{host}")))
        {
            return None;
        }
        match self.kind {
            Forge::GitHub => match local.split_once('+') {
                Some((id, _)) if id.parse::<u64>().is_ok() => Some(self.endpoint(&["user", id])),
                _ => Some(self.endpoint(&["users", local])),
            },
            Forge::GitLab => {
                let (id, _) = local.split_once('-')?;
                id.parse::<u64>().ok()?;
                Some(self.endpoint(&["v4", "users", id]))
            }
            Forge::BitbucketCloud | Forge::BitbucketServer => None,
        }
    }

    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.api.clone();
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .extend(segments.iter().copied());
        url
    }

    fn graphql(&self, fields: &str) -> Url {
        let mut url = self.endpoint(&["graphql"]);
        let project = serde_json::to_string(&self.project).unwrap();
        url.query_pairs_mut().append_pair(
            "query",
            &format!("{{project(fullPath:{project}){{{fields}}}}}"),
        );
        url
    }

    fn picture(&self, lookup: &Lookup, json: &impl Fn(&Url) -> Option<Value>) -> Option<Url> {
        let field = |url: Url, pointer: &str| -> Option<String> {
            Some(json(&url)?.pointer(pointer)?.as_str()?.to_owned())
        };
        let picture = match (&self.kind, lookup) {
            (Forge::BitbucketCloud, Lookup::Owner) => {
                let (workspace, repo) = self.project.split_once('/')?;
                field(
                    self.endpoint(&["workspaces", workspace]),
                    "/links/avatar/href",
                )
                .or_else(|| {
                    let data = json(&self.endpoint(&["repositories", workspace, repo]))?;
                    ["/workspace/links/avatar/href", "/owner/links/avatar/href"]
                        .iter()
                        .find_map(|p| {
                            data.pointer(p)?
                                .as_str()
                                .filter(|href| !href.is_empty())
                                .map(str::to_owned)
                        })
                })
            }
            (Forge::BitbucketCloud, Lookup::Author { commit, .. }) => {
                let (workspace, repo) = self.project.split_once('/')?;
                field(
                    self.endpoint(&[
                        "repositories",
                        workspace,
                        repo,
                        "commit",
                        commit.as_deref()?,
                    ]),
                    "/author/user/links/avatar/href",
                )
            }
            (Forge::BitbucketServer, Lookup::Owner) => {
                let (key, _) = self.project.split_once('/')?;
                return Some(self.endpoint(&["projects", key, "avatar.png"]));
            }
            (Forge::BitbucketServer, Lookup::Author { commit, email }) => {
                let (key, repo) = self.project.split_once('/')?;
                let avatar = |user: &Value| {
                    if let Some(url) = user["avatarUrl"].as_str().filter(|s| !s.is_empty()) {
                        return self.api.join(url).ok();
                    }
                    if let Some(profile) =
                        user.pointer("/links/self/0/href").and_then(Value::as_str)
                    {
                        return self
                            .api
                            .join(&format!("{}/avatar.png", profile.trim_end_matches('/')))
                            .ok();
                    }
                    let mut profile = self.api.join("../../../").ok()?;
                    profile.path_segments_mut().ok()?.pop_if_empty().extend([
                        "users",
                        user["slug"].as_str()?,
                        "avatar.png",
                    ]);
                    Some(profile)
                };
                return commit
                    .as_deref()
                    .and_then(|sha| {
                        let info = json(
                            &self.endpoint(&["projects", key, "repos", repo, "commits", sha]),
                        )?;
                        avatar(&info["author"])
                    })
                    .or_else(|| {
                        let mut users = self.endpoint(&["users"]);
                        users
                            .query_pairs_mut()
                            .append_pair("filter", email)
                            .append_pair("avatarSize", "96");
                        let page = json(&users)?;
                        let user = page["values"].as_array()?.iter().find(|u| {
                            u["emailAddress"]
                                .as_str()
                                .is_some_and(|address| address.eq_ignore_ascii_case(email))
                        })?;
                        avatar(user)
                    });
            }
            (Forge::GitHub, Lookup::Owner) => {
                let (owner, _) = self.project.split_once('/')?;
                field(self.endpoint(&["users", owner]), "/avatar_url")
            }
            (Forge::GitHub, Lookup::Author { commit, email }) => {
                let (owner, repo) = self.project.split_once('/')?;
                let by_commit = |param: &str, value: &str| {
                    // The list response includes the linked account without downloading the diff.
                    let mut url = self.endpoint(&["repos", owner, repo, "commits"]);
                    url.query_pairs_mut()
                        .append_pair("per_page", "1")
                        .append_pair(param, value);
                    field(url, "/0/author/avatar_url")
                };
                commit
                    .as_deref()
                    .and_then(|sha| by_commit("sha", sha))
                    .or_else(|| field(self.noreply_user(email)?, "/avatar_url"))
                    .or_else(|| by_commit("author", email))
                    .or_else(|| {
                        // An SSH-only private clone can still have a publicly listed author.
                        let mut search = self.endpoint(&["search", "users"]);
                        let query = format!("{} in:email", serde_json::to_string(email).ok()?);
                        search
                            .query_pairs_mut()
                            .append_pair("q", &query)
                            .append_pair("per_page", "1");
                        let login = field(search, "/items/0/login")?;
                        let user = json(&self.endpoint(&["users", &login]))?;
                        if !user["email"].as_str()?.eq_ignore_ascii_case(email) {
                            return None;
                        }
                        Some(user["avatar_url"].as_str()?.to_owned())
                    })
            }
            (Forge::GitLab, Lookup::Owner) => {
                let project = json(&self.endpoint(&["v4", "projects", &self.project]))?;
                ["/namespace/avatar_url", "/owner/avatar_url"]
                    .iter()
                    .find_map(|p| project.pointer(p)?.as_str().filter(|s| !s.is_empty()))
                    .map(str::to_owned)
            }
            (Forge::GitLab, Lookup::Author { commit, email }) => commit
                .as_ref()
                .and_then(|sha| {
                    let sha = serde_json::to_string(sha).ok()?;
                    let url = self.graphql(&format!(
                        "repository{{commit(ref:{sha}){{author{{avatarUrl}}}}}}"
                    ));
                    field(url, "/data/project/repository/commit/author/avatarUrl")
                })
                .or_else(|| field(self.noreply_user(email)?, "/avatar_url"))
                .or_else(|| {
                    let mut url = self.endpoint(&["v4", "avatar"]);
                    url.query_pairs_mut()
                        .append_pair("email", email)
                        .append_pair("size", "96");
                    field(url, "/avatar_url")
                }),
        }?;
        if picture.trim().is_empty() {
            return None;
        }
        match self.kind {
            Forge::GitLab => self.api.join("../").ok()?.join(&picture).ok(),
            _ => self.api.join(&picture).ok(),
        }
    }
}

pub(super) struct Connection {
    remote: Remote,
    api: Option<Api>,
    retry: Instant,
    token: OnceCell<Option<Credential>>,
}

impl Connection {
    pub fn new(remote: Remote) -> Self {
        Self {
            remote,
            api: None,
            retry: Instant::now(),
            token: OnceCell::new(),
        }
    }

    pub fn photo(&mut self, lookup: &Lookup) -> Option<image::DynamicImage> {
        if self.retry <= Instant::now() {
            self.retry = Instant::now() + super::RETRY;
            self.token.take();
            if self.api.is_none() {
                self.api = self.remote.discover(&|url| self.json(url));
            }
        }
        let load = |url: Url| super::thumbnail(&self.get(&url)?);
        self.api
            .as_ref()?
            .picture(lookup, &|url| self.json(url))
            .and_then(load)
            .or_else(|| load(self.remote.github_email_avatar(lookup)?))
    }

    pub fn forge(&self) -> Option<Forge> {
        self.api.as_ref().map(|api| api.kind)
    }

    fn trusted(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && (url.origin() == self.remote.web.origin()
                || url.port().is_none()
                    && (self.remote.public_host("github.com")
                        && url.host_str() == Some("api.github.com")
                        || self.remote.public_host("bitbucket.org")
                            && url.host_str() == Some("api.bitbucket.org")))
    }

    fn sign_in(&self, url: &Url) -> bool {
        self.trusted(url)
            && self.token.get().is_none()
            && self
                .token
                .get_or_init(|| {
                    let cloud = self.remote.public_host("bitbucket.org");
                    // Cloud API tokens may have a separate credential with an Atlassian email.
                    if cloud && url.host_str() == Some("api.bitbucket.org") {
                        if let Some(cred) = credential(&url.join("/").ok()?) {
                            return Some(cred);
                        }
                    }
                    credential(&self.remote.web)
                })
                .is_some()
    }

    fn json(&self, url: &Url) -> Option<Value> {
        let data: Value = serde_json::from_slice(&self.get(url)?).ok()?;
        // GitLab can hide a private project with a successful response containing null.
        if url.path().ends_with("/api/graphql")
            && data.pointer("/data/project").is_some_and(Value::is_null)
            && self.sign_in(url)
        {
            return serde_json::from_slice(&self.get(url)?).ok();
        }
        Some(data)
    }

    fn get(&self, url: &Url) -> Option<Vec<u8>> {
        let mut url = url.clone();
        for _ in 0..5 {
            require_gravatar_photo(&mut url);
            if !url.username().is_empty()
                || url.password().is_some()
                || !(url.scheme() == "https"
                    || url.scheme() == "http" && url.origin() == self.remote.web.origin())
            {
                return None;
            }
            let auth = if self.trusted(&url) {
                self.token.get().and_then(Option::as_ref).and_then(|cred| {
                    let basic = self.remote.public_host("bitbucket.org")
                        || url.path().contains("/rest/api/1.0/")
                        || self
                            .api
                            .as_ref()
                            .is_some_and(|api| matches!(api.kind, Forge::BitbucketServer));
                    cred.curl_config(basic)
                })
            } else {
                None
            };
            match download(&url, auth.as_deref())? {
                Reply::Body(data) => return Some(data),
                Reply::Redirect(to) if to.scheme() == "https" || url.scheme() == "http" => url = to,
                Reply::Denied if self.sign_in(&url) => continue,
                _ => return None,
            }
        }
        None
    }
}

// Some hosts redirect missing portraits to a generated Gravatar pattern.
fn require_gravatar_photo(url: &mut Url) {
    if url.path().starts_with("/avatar/")
        && url
            .domain()
            .is_some_and(|host| host == "gravatar.com" || host.ends_with(".gravatar.com"))
    {
        let params: Vec<_> = url
            .query_pairs()
            .filter(|(k, _)| !matches!(k.as_ref(), "d" | "default" | "f" | "forcedefault"))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(params)
            .append_pair("d", "404");
    }
}

fn credential(web: &Url) -> Option<Credential> {
    let mut git = crate::git::command(&std::env::temp_dir());
    git.args([
        "-c",
        "credential.interactive=never",
        "-c",
        "core.askPass=",
        "credential",
        "fill",
    ])
    .env("GIT_ASKPASS", "")
    .env("SSH_ASKPASS", "")
    .env("GCM_INTERACTIVE", "Never");
    let input = format!("url={web}\n\n");
    let out = crate::git::run_process(git, Some(input.as_bytes()), false).ok()?;
    Credential::parse(std::str::from_utf8(&out).ok()?)
}

struct Credential {
    username: String,
    password: String,
}

impl Credential {
    fn parse(fields: &str) -> Option<Self> {
        let get = |key: &str| {
            fields
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        };
        Some(Self {
            username: get("username=").unwrap_or_default().into(),
            password: get("password=")?.into(),
        })
    }

    fn curl_config(&self, basic: bool) -> Option<String> {
        if basic && self.username != "x-token-auth" {
            if self.username.is_empty() || self.username.contains(':') {
                return None;
            }
            return Some(format!(
                "user = {}",
                serde_json::to_string(&format!("{}:{}", self.username, self.password)).ok()?
            ));
        }
        Some(format!(
            "header = {}",
            serde_json::to_string(&format!("Authorization: Bearer {}", self.password)).ok()?
        ))
    }
}

enum Reply {
    Body(Vec<u8>),
    Redirect(Url),
    Denied,
}

fn download(url: &Url, token: Option<&str>) -> Option<Reply> {
    const MAX: usize = 4 * 1024 * 1024;
    let mut curl = Command::new("curl");
    curl.args([
        "--disable",
        "--silent",
        "--globoff",
        "--proto",
        "=http,https",
        "--connect-timeout",
        "3",
        "--max-time",
        "8",
        "--max-filesize",
        &MAX.to_string(),
        "--user-agent",
        "GitGui",
        "--write-out",
        "\n%{http_code}\t%{redirect_url}",
    ]);
    if token.is_some() {
        // Supply credentials on stdin. Each redirect is checked again before sending a header.
        curl.args(["--config", "-"]).stdin(Stdio::piped());
    } else {
        curl.stdin(Stdio::null());
    }
    let mut child = curl
        .arg("--")
        .arg(url.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(token) = token {
        writeln!(child.stdin.take()?, "{token}").ok()?;
    }
    let mut data = Vec::new();
    // Older system curl versions cannot enforce --max-filesize on chunked responses.
    child
        .stdout
        .take()?
        .take((MAX + 8192) as u64)
        .read_to_end(&mut data)
        .ok()?;
    if !child.wait().ok()?.success() {
        return None;
    }
    let end = data.iter().rposition(|b| *b == b'\n')?;
    if end > MAX {
        return None;
    }
    let (status, redirect) = std::str::from_utf8(&data[end + 1..])
        .ok()?
        .split_once('\t')?;
    match status {
        "200" => {
            data.truncate(end);
            Some(Reply::Body(data))
        }
        "301" | "302" | "303" | "307" | "308" => Some(Reply::Redirect(url.join(redirect).ok()?)),
        "401" | "403" | "404" => Some(Reply::Denied),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_github_email_photos_and_provider_gravatars_handle_missing_accounts() {
        let author = Lookup::Author {
            email: "one+two@example.test".into(),
            commit: None,
        };
        let github = Remote::parse("git@github.com:team/r.git").unwrap();
        let url = github.github_email_avatar(&author).unwrap();
        assert_eq!(
            url.as_str(),
            "https://avatars.githubusercontent.com/u/e?email=one%2Btwo%40example.test&s=96"
        );
        assert!(!Connection::new(github.clone()).trusted(&url));
        assert!(github.github_email_avatar(&Lookup::Owner).is_none());
        assert!(Remote::parse("git@github.example:team/r.git")
            .unwrap()
            .github_email_avatar(&author)
            .is_none());
        let mut url =
            Url::parse("https://secure.gravatar.com/avatar/abc?s=96&d=retro&forcedefault=y")
                .unwrap();
        require_gravatar_photo(&mut url);
        assert_eq!(url.query(), Some("s=96&d=404"));
        let mut url = Url::parse("https://images.example/avatar/abc?d=retro").unwrap();
        require_gravatar_photo(&mut url);
        assert_eq!(url.query(), Some("d=retro"));
    }

    #[test]
    fn bitbucket_cloud_uses_the_commit_author_and_workspace() {
        let canonical = Remote::parse("https://bitbucket.org/team/project.git").unwrap();
        for clone in [
            "git@bitbucket.org:team/project.git",
            "ssh://git@altssh.bitbucket.org:443/team/project.git",
        ] {
            let remote = Remote::parse(clone).unwrap();
            assert_eq!(remote.key, canonical.key);
            let api = remote
                .discover(&|_| panic!("Cloud needs no discovery request"))
                .unwrap();
            let lookup = Lookup::Author {
                email: "dev@example.test".into(),
                commit: Some("abc".into()),
            };
            let photo = api.picture(&lookup, &|url| {
                assert_eq!(url.as_str(), "https://api.bitbucket.org/2.0/repositories/team/project/commit/abc");
                Some(json!({"author":{"user":{"links":{"avatar":{"href":"https://cdn.example/author.png"}}}},
                            "committer":{"user":{"links":{"avatar":{"href":"https://cdn.example/wrong.png"}}}}}))
            }).unwrap();
            assert_eq!(photo.as_str(), "https://cdn.example/author.png");
            assert!(api
                .picture(&lookup, &|_| Some(
                    json!({"author":{"raw":"Someone <dev@example.test>"}})
                ))
                .is_none());
            let owner = api
                .picture(&Lookup::Owner, &|url| {
                    assert_eq!(url.path(), "/2.0/workspaces/team");
                    Some(json!({"links":{"avatar":{"href":"https://cdn.example/team.png"}}}))
                })
                .unwrap();
            let client = Connection::new(remote);
            assert!(client.trusted(&api.api));
            for untrusted in [
                photo,
                owner,
                Url::parse("https://api.bitbucket.org:444/").unwrap(),
                Url::parse("https://api.bitbucket.org.example/").unwrap(),
            ] {
                assert!(!client.trusted(&untrusted));
            }
        }
        let cred =
            Credential::parse("username=user@example.test\npassword=sample-token\n").unwrap();
        assert_eq!(
            cred.curl_config(true).as_deref(),
            Some(r#"user = "user@example.test:sample-token""#)
        );
        assert_eq!(
            Credential::parse("username=x-token-auth\npassword=sample-token\n")
                .unwrap()
                .curl_config(true)
                .as_deref(),
            Some(r#"header = "Authorization: Bearer sample-token""#)
        );
    }

    #[test]
    fn bitbucket_server_uses_its_context_and_only_matches_the_authors_email() {
        for (clone, prefix) in [
            ("ssh://git@code.example:7999/KEY/project.git", ""),
            (
                "https://code.example:8443/tools/scm/KEY/project.git",
                "/tools",
            ),
        ] {
            let remote = Remote::parse(clone).unwrap();
            let api = remote
                .discover(&|url| {
                    (url.path() == format!("{prefix}/rest/api/1.0/projects/KEY/repos/project"))
                        .then(|| json!({"slug":"project","project":{"key":"KEY"}}))
                })
                .unwrap();
            let author = Lookup::Author {
                email: "dev+git@example.test".into(),
                commit: Some("abc".into()),
            };
            let photo = api.picture(&author, &|url| {
                if url.path().ends_with("/commits/abc") {
                    return Some(json!({"author":{"name":"Unlinked"}}));
                }
                assert_eq!(url.path(),format!("{prefix}/rest/api/1.0/users"));
                assert!(url.query_pairs().any(|(k,v)| k == "filter" && v == "dev+git@example.test"));
                Some(json!({"values":[{"slug":"wrong","emailAddress":"dev+git@example.test.invalid"},
                                      {"slug":"sam","emailAddress":"Dev+Git@example.test"}]}))
            }).unwrap();
            assert_eq!(photo.path(), format!("{prefix}/users/sam/avatar.png"));
            let owner = api.picture(&Lookup::Owner, &|_| panic!()).unwrap();
            assert_eq!(
                owner.path(),
                format!("{prefix}/rest/api/1.0/projects/KEY/avatar.png")
            );
            assert_eq!(owner.origin(), remote.web.origin());
            let photo = api
                .picture(&author, &|_| {
                    Some(json!({"author":{"avatarUrl":"/account/alex.jpg"}}))
                })
                .unwrap();
            assert_eq!(photo.path(), "/account/alex.jpg");
        }
    }

    #[test]
    fn discovers_forges_on_custom_domains_and_below_a_path() {
        for url in [
            "/tmp/group/repo",
            "../group/repo",
            "file:///tmp/group/repo",
            "ext::other/group/repo",
            "C:\\group\\repo",
        ] {
            assert!(Remote::parse(url).is_none(), "{url}");
        }
        let ssh = Remote::parse("ssh://git@forge.example:2222/team/r.git").unwrap();
        let https = Remote::parse("https://user:secret@forge.example/team/r.git?token=x").unwrap();
        assert_eq!(ssh.web, https.web);
        assert_eq!(
            ssh.key,
            Remote::parse("git@forge.example:team/r").unwrap().key
        );
        let api = ssh
            .discover(&|url| {
                assert_eq!(url.as_str(), "https://forge.example/api/v3/");
                Some(json!({"current_user_url": "https://forge.example/api/v3/user"}))
            })
            .unwrap();
        let author = Lookup::Author {
            email: "author@domain.test".into(),
            commit: Some("abcd".into()),
        };
        let photo = api.picture(&author, &|url| {
            assert_eq!(url.path(), "/api/v3/repos/team/r/commits");
            assert!(url.query_pairs().any(|(k,v)| k == "sha" && v == "abcd"));
            Some(json!([{"author":{"avatar_url":"/avatars/u/17"}, "committer":{"avatar_url":"/wrong"}}]))
        }).unwrap();
        assert_eq!(photo.as_str(), "https://forge.example/avatars/u/17");

        let gitlab = Remote::parse("https://code.example:8443/tools/group/sub/repo.git").unwrap();
        assert_eq!(gitlab.owner(), "sub");
        assert_eq!(
            Remote::parse("git@forge.example:Design%20Team/repo.git")
                .unwrap()
                .owner(),
            "Design Team"
        );
        let api = gitlab
            .discover(&|url| {
                assert_eq!(url.host_str(), Some("code.example"));
                (url.path() == "/tools/api/graphql").then(|| json!({"data":{"project":null}}))
            })
            .unwrap();
        let photo = api.picture(&author, &|url| {
            assert_eq!(url.path(), "/tools/api/graphql");
            let query = url.query_pairs().next().unwrap().1;
            assert!(query.contains("project(fullPath:\"group/sub/repo\")"));
            assert!(query.contains("commit(ref:\"abcd\")"));
            Some(json!({"data":{"project":{"repository":{"commit":{"author":{"avatarUrl":"uploads/person.png"}}}}}}))
        }).unwrap();
        assert_eq!(
            photo.as_str(),
            "https://code.example:8443/tools/uploads/person.png"
        );
        let owner = api.picture(&Lookup::Owner, &|url| {
            assert_eq!(url.path(), "/tools/api/v4/projects/group%2Fsub%2Frepo");
            Some(json!({"namespace":{"avatar_url":"/tools/uploads/group.png"},"avatar_url":"/project.png"}))
        }).unwrap();
        assert_eq!(
            owner.as_str(),
            "https://code.example:8443/tools/uploads/group.png"
        );
    }

    #[test]
    fn public_hosts_resolve_local_authors_and_keep_credentials_on_their_origin() {
        for (remote, email, api_path) in [
            (
                "git@ssh.github.com:org/repo.git",
                "13+oldname@users.noreply.github.com",
                "/user/13",
            ),
            (
                "git@altssh.gitlab.com:org/repo.git",
                "sam+dev@somewhere.test",
                "/api/v4/avatar",
            ),
            (
                "https://gitlab.com/org/repo.git",
                "42-sam@users.noreply.gitlab.com",
                "/api/v4/users/42",
            ),
        ] {
            let remote = Remote::parse(remote).unwrap();
            let api = remote
                .discover(&|_| panic!("Public host should already be known"))
                .unwrap();
            let author = Lookup::Author {
                email: email.into(),
                commit: None,
            };
            let photo = api
                .picture(&author, &|url| {
                    assert_eq!(url.path(), api_path);
                    if api_path == "/api/v4/avatar" {
                        assert!(url.query_pairs().any(|(k, v)| k == "email" && v == email));
                    }
                    Some(json!({"avatar_url":"https://cdn.example/portrait.jpg"}))
                })
                .unwrap();
            let client = Connection::new(remote);
            assert!(client.trusted(&api.api));
            assert!(!client.trusted(&photo));
            assert!(!client.trusted(&Url::parse("https://api.github.com:4321/").unwrap()));
            assert!(!client.trusted(&Url::parse("http://github.com/").unwrap()));
        }
    }
}
