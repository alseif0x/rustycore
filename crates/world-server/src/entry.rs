//! Public world-server entry points; startup body is `app::run_inner`.

use super::*;

pub fn run(args: Vec<String>) -> Pin<Box<dyn Future<Output = Result<ExitCode>> + Send + 'static>> {
    run_with_modules(args, wow_module_api::ModuleRegistry::new())
}

pub fn run_with_modules(
    args: Vec<String>,
    modules: wow_module_api::ModuleRegistry,
) -> Pin<Box<dyn Future<Output = Result<ExitCode>> + Send + 'static>> {
    run_with_shared_modules(args, Arc::new(modules))
}

pub fn run_with_shared_modules(
    args: Vec<String>,
    modules: Arc<wow_module_api::ModuleRegistry>,
) -> Pin<Box<dyn Future<Output = Result<ExitCode>> + Send + 'static>> {
    Box::pin(super::run_inner(args, modules, ""))
}

pub fn run_with_composition(
    args: Vec<String>,
    modules: wow_module_api::ModuleRegistry,
    module_lock: &'static str,
) -> Pin<Box<dyn Future<Output = Result<ExitCode>> + Send + 'static>> {
    run_with_shared_composition(args, Arc::new(modules), module_lock)
}

pub fn run_with_shared_composition(
    args: Vec<String>,
    modules: Arc<wow_module_api::ModuleRegistry>,
    module_lock: &'static str,
) -> Pin<Box<dyn Future<Output = Result<ExitCode>> + Send + 'static>> {
    Box::pin(super::run_inner(args, modules, module_lock))
}
