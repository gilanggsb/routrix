use ort::execution_providers::ExecutionProviderDispatch;


/// Represents the set of parameters for the inference engine
/// 
/// The easiest way to instanciate sound parameters is to use the
/// `default()` constructor and then use individual setters as needed.
pub struct RuntimeParameters {
    /// Number ot threads (default: 4)
    threads: usize,
    /// Execution providers (default: none (-> CPU))
    execution_providers: Vec<ExecutionProviderDispatch>,
    /// PATCH: weight prepacking (default: None, ie. ORT default, on)
    prepacking: Option<bool>,
    /// PATCH: memory pattern optimization (default: None, ie. ORT default, on)
    memory_pattern: Option<bool>,
    /// PATCH: shrink the CPU memory arena after every run (default: false)
    arena_shrink: bool,
}

impl RuntimeParameters {
    pub fn new(threads: usize, execution_providers: impl IntoIterator<Item = ExecutionProviderDispatch>) -> Self {
        Self {
            threads,
            execution_providers: execution_providers.into_iter().collect(),
            prepacking: None,
            memory_pattern: None,
            arena_shrink: false,
        }
    }

    /// Set the number ot threads (default: 4)
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// Set the execution providers (default: none, ie. CPU)
    pub fn with_execution_providers(mut self, execution_providers: impl IntoIterator<Item = ExecutionProviderDispatch>) -> Self {
        self.execution_providers = execution_providers.into_iter().collect();
        self
    }

    /// PATCH: enable or disable weight prepacking (default: ORT default)
    pub fn with_prepacking(mut self, enable: bool) -> Self {
        self.prepacking = Some(enable);
        self
    }

    /// PATCH: enable or disable memory pattern optimization (default: ORT default)
    pub fn with_memory_pattern(mut self, enable: bool) -> Self {
        self.memory_pattern = Some(enable);
        self
    }

    /// PATCH: shrink the CPU memory arena after every run (default: false)
    pub fn with_arena_shrink(mut self, enable: bool) -> Self {
        self.arena_shrink = enable;
        self
    }

    /// PATCH: the prepacking option, if set
    pub fn prepacking(&self) -> Option<bool> {
        self.prepacking
    }

    /// PATCH: the memory pattern option, if set
    pub fn memory_pattern(&self) -> Option<bool> {
        self.memory_pattern
    }

    /// PATCH: whether the arena is shrunk after every run
    pub fn arena_shrink(&self) -> bool {
        self.arena_shrink
    }

    /// Get the number of threads
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Get the execution providers
    pub fn execution_providers(&self) -> &[ExecutionProviderDispatch] {
        &self.execution_providers
    }
    
    // Move out the execution providers
    pub(crate) fn into_execution_providers(self) -> std::vec::IntoIter<ExecutionProviderDispatch> {
        self.execution_providers.into_iter()
    }
        
}


impl Default for RuntimeParameters {
    fn default() -> Self {
        Self::new(4, [])
    }
}