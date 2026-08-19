//! Lookup table mapping [`ProviderId`] to a [`Provider`] implementation.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::model::ProviderId;
use crate::providers::{
    ArclightProvider, FabricProvider, ForgeProvider, MohistProvider, PaperProject, PaperProvider,
    Provider, PurpurProvider, VanillaProvider,
};

/// Registry of available providers.
#[derive(Debug, Clone, Default)]
pub struct ProviderRegistry {
    providers: BTreeMap<ProviderId, Arc<dyn Provider>>,
}

impl ProviderRegistry {
    /// Creates an empty registry.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Creates a registry populated with every built-in provider.
    pub fn with_builtins() -> Self {
        let mut registry = Self::empty();
        registry.register(Arc::new(VanillaProvider::new()));
        registry.register(Arc::new(PaperProvider::new(PaperProject::Paper)));
        registry.register(Arc::new(PaperProvider::new(PaperProject::Velocity)));
        registry.register(Arc::new(PaperProvider::new(PaperProject::Folia)));
        registry.register(Arc::new(PaperProvider::new(PaperProject::Waterfall)));
        registry.register(Arc::new(PurpurProvider::new()));
        registry.register(Arc::new(FabricProvider::new()));
        registry.register(Arc::new(ForgeProvider::new()));
        registry.register(Arc::new(MohistProvider::new()));
        registry.register(Arc::new(ArclightProvider::new()));
        registry
    }

    /// Registers `provider`, replacing any provider with the same identifier.
    pub fn register(&mut self, provider: Arc<dyn Provider>) {
        self.providers.insert(provider.id(), provider);
    }

    /// Looks up a provider by identifier.
    pub fn get(&self, id: &str) -> Result<Arc<dyn Provider>> {
        self.providers
            .iter()
            .find(|(key, _)| key.as_str() == id)
            .map(|(_, provider)| Arc::clone(provider))
            .ok_or_else(|| Error::UnknownProvider {
                provider: id.to_owned(),
            })
    }

    /// Identifiers of every registered provider, sorted.
    pub fn ids(&self) -> Vec<ProviderId> {
        self.providers.keys().cloned().collect()
    }
}
