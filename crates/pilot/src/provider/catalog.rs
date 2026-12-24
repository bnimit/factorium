//! Stable direct connections and immutable, tariff-bound model references.
use super::*;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Adapter {
    Openai,
    Anthropic,
}

impl Adapter {
    pub fn direct(name: &str) -> Result<Self> {
        match name {
            "openai" => Ok(Self::Openai),
            "anthropic" => Ok(Self::Anthropic),
            _ => anyhow::bail!("unsupported adapter"),
        }
    }
    pub(super) fn validate(self, model: &str) -> Result<()> {
        let prefix = match self {
            Self::Openai => "gpt-",
            Self::Anthropic => "claude-",
        };
        ensure!(
            model.starts_with(prefix)
                && model.len() > prefix.len()
                && model.len() <= 96
                && model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                && !model.ends_with("latest"),
            "pin a direct model"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelRef {
    pub connection: String,
    pub adapter: Adapter,
    pub model: String,
    pub revision: String,
}
impl ModelRef {
    pub fn id(&self) -> String {
        hash(json!(self).to_string())
    }
}

pub fn direct_id(tenant: &str, project: &str, name: &str) -> String {
    hash(json!(["direct-v1", tenant, project, name]).to_string())
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    version: u8,
    routes: Vec<ModelRef>,
}
impl Catalog {
    pub fn direct(tenant: &str, project: &str, tariffs: &[Tariff]) -> Result<Self> {
        let mut routes = Vec::new();
        for t in tariffs {
            t.maximum()?;
            let route = ModelRef {
                connection: direct_id(tenant, project, &t.provider),
                adapter: Adapter::direct(&t.provider)?,
                model: t.model.clone(),
                revision: hash(json!(t).to_string()),
            };
            routes.push(route);
        }
        let catalog = Self { version: 1, routes };
        // Legacy clients still submit a bare model pin. Never guess which
        // credential a bare pin means.
        for t in tariffs {
            catalog.resolve(None, &t.model)?;
        }
        Ok(catalog)
    }
    pub fn resolve(&self, connection: Option<&str>, model: &str) -> Result<&ModelRef> {
        ensure!(self.version == 1, "unknown catalog version");
        let mut matches = self
            .routes
            .iter()
            .filter(|r| r.model == model && connection.is_none_or(|c| c == r.connection));
        let route = matches.next().context("missing model reference")?;
        ensure!(matches.next().is_none(), "ambiguous model reference");
        Ok(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collision_requires_connection_even_for_same_adapter() {
        let t = Tariff {
            provider: "openai".into(),
            model: "gpt-shared".into(),
            input_micros_per_million: 1,
            output_micros_per_million: 1,
        };
        let mut catalog = Catalog::direct("team", "project", &[t]).unwrap();
        let mut other = catalog.routes[0].clone();
        other.connection = "personal".into();
        catalog.routes.push(other.clone());
        assert!(catalog.resolve(None, "gpt-shared").is_err());
        assert_eq!(
            catalog.resolve(Some("personal"), "gpt-shared").unwrap(),
            &other
        );
        assert_ne!(catalog.routes[0].id(), other.id());
        assert!(catalog.resolve(Some("missing"), "gpt-shared").is_err());
        assert!(Adapter::direct("unknown").is_err());
    }
}
