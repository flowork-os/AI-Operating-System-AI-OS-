use serde::Deserialize;
use std::io::Read;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SEARCH_URL: &str = "https://api.github.com/search/repositories";
const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
const MAX_RESPONSE_BYTES: u64 = 256 * 1024;
const REPOSITORY_LIMIT: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrendingRepository {
    pub full_name: String,
    pub language: Option<String>,
    pub stars: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    items: Vec<RepositoryResponse>,
}

#[derive(Deserialize)]
struct RepositoryResponse {
    full_name: String,
    language: Option<String>,
    stargazers_count: u64,
}

impl TrendingRepository {
    pub fn github_url(&self) -> Option<String> {
        repository_name_from_path(&format!("/{}", self.full_name))
            .filter(|name| name == &self.full_name)
            .map(|name| format!("https://github.com/{name}"))
    }
}

pub fn start_fetcher() -> Receiver<Result<Vec<TrendingRepository>, String>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("flowork-github-trending".into())
        .spawn(move || loop {
            if sender.send(fetch_trending_repositories()).is_err() {
                break;
            }
            thread::sleep(REFRESH_INTERVAL);
        })
        .expect("Failed to start the GitHub Trending feed");
    receiver
}

fn fetch_trending_repositories() -> Result<Vec<TrendingRepository>, String> {
    let since = utc_date(SystemTime::now())
        .ok_or_else(|| "System clock is before the Unix epoch".to_string())?;
    let since = utc_date_from_days(days_from_date(&since).saturating_sub(7));
    let url = format!(
        "{SEARCH_URL}?q=created%3A%3E%3D{since}&sort=stars&order=desc&per_page={REPOSITORY_LIMIT}"
    );
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent("FloworkDesktopHub/0.1.0")
        .build();
    let response = agent
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|error| format!("GitHub repository search failed: {error}"))?;

    let mut body = String::new();
    response
        .into_reader()
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_string(&mut body)
        .map_err(|error| format!("GitHub repository response read failed: {error}"))?;
    if body.len() as u64 > MAX_RESPONSE_BYTES {
        return Err("GitHub repository response exceeded the size limit".into());
    }

    parse_trending_repositories(&body)
}

fn parse_trending_repositories(body: &str) -> Result<Vec<TrendingRepository>, String> {
    let response: SearchResponse = serde_json::from_str(body)
        .map_err(|error| format!("GitHub repository response was invalid: {error}"))?;
    let repositories = response
        .items
        .into_iter()
        .filter_map(|repository| {
            repository_name_from_path(&format!("/{}", repository.full_name)).map(|full_name| {
                TrendingRepository {
                    full_name,
                    language: repository.language,
                    stars: repository.stargazers_count,
                }
            })
        })
        .take(REPOSITORY_LIMIT)
        .collect::<Vec<_>>();
    if repositories.is_empty() {
        return Err("GitHub repository search returned no repositories".into());
    }
    Ok(repositories)
}

fn repository_name_from_path(path: &str) -> Option<String> {
    let mut segments = path.trim_matches('/').split('/');
    let owner = segments.next()?;
    let repository = segments.next()?;
    if segments.next().is_some()
        || ![owner, repository]
            .iter()
            .all(|segment| !segment.is_empty() && segment.bytes().all(is_repo_name_byte))
    {
        return None;
    }
    Some(format!("{owner}/{repository}"))
}

fn is_repo_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

fn utc_date(time: SystemTime) -> Option<String> {
    let days = time.duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400;
    Some(utc_date_from_days(days))
}

fn days_from_date(date: &str) -> u64 {
    let mut parts = date.split('-').filter_map(|part| part.parse::<u64>().ok());
    let (Some(year), Some(month), Some(day)) = (parts.next(), parts.next(), parts.next()) else {
        return 0;
    };
    let year = year as i64 - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = month as i64;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146_097 + day_of_era - 719_468).max(0) as u64
}

fn utc_date_from_days(days_since_epoch: u64) -> String {
    let days = days_since_epoch as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::{
        days_from_date, parse_trending_repositories, repository_name_from_path, utc_date_from_days,
    };

    #[test]
    fn parses_github_search_results_and_limits_the_list() {
        let items = (1..=6)
            .map(|index| {
                serde_json::json!({
                    "full_name": format!("owner-{index}/repo-{index}"),
                    "language": "Rust",
                    "stargazers_count": index * 100
                })
            })
            .collect::<Vec<_>>();
        let response = serde_json::json!({ "items": items }).to_string();
        let repositories = parse_trending_repositories(&response).unwrap();

        assert_eq!(repositories.len(), 5);
        assert_eq!(repositories[0].full_name, "owner-1/repo-1");
        assert_eq!(repositories[0].language.as_deref(), Some("Rust"));
        assert_eq!(repositories[0].stars, 100);
        assert_eq!(
            repositories[0].github_url().as_deref(),
            Some("https://github.com/owner-1/repo-1")
        );
    }

    #[test]
    fn rejects_repository_paths_that_cannot_form_safe_github_links() {
        assert_eq!(
            repository_name_from_path("/owner/repo/"),
            Some("owner/repo".into())
        );
        assert_eq!(repository_name_from_path("/owner/repo/issues"), None);
        assert_eq!(
            repository_name_from_path("/owner/repo?redirect=example"),
            None
        );
    }

    #[test]
    fn converts_utc_dates_around_epoch_and_leap_day() {
        for date in ["1970-01-01", "2000-02-29", "2026-12-06"] {
            assert_eq!(utc_date_from_days(days_from_date(date)), date);
        }
    }
}
