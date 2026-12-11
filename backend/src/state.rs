use sqlx::SqlitePool;

use crate::{
    analysis::DatabaseAnalysisService,
    backup::scheduler::CronBackupService,
    config::AppConfig,
    db::{
        repo_analysis::AnalysisRepo, repo_backups::BackupRepo, repo_connections::ConnectionRepo,
        repo_jobs::JobRepo, repo_presets::PresetRepo, repo_queries::QueryWorkspaceRepo,
    },
    drivers::DriverRegistry,
    extensions::ExtensionRegistry,
    jobs::manager::JobManager,
    security::{
        crypto::CredentialVault,
        lock_manager::LockManager,
        request_guard::{SqlitePathPolicy, UnlockRateLimiter},
        ssh_tunnel::TunnelManager,
    },
};

#[derive(Clone)]
#[allow(dead_code)]
pub struct AppState {
    pub config: AppConfig,
    pub meta_pool: SqlitePool,
    pub vault: CredentialVault,
    pub connections: ConnectionRepo,
    pub queries: QueryWorkspaceRepo,
    pub presets: PresetRepo,
    pub backups: BackupRepo,
    pub extensions: ExtensionRegistry,
    pub job_manager: JobManager,
    pub cron_backups: CronBackupService,
    pub drivers: DriverRegistry,
    pub lock_manager: LockManager,
    pub unlock_rate_limiter: UnlockRateLimiter,
    pub analysis_repo: AnalysisRepo,
    pub analysis_service: DatabaseAnalysisService,
}

impl AppState {
    pub fn new(config: AppConfig, meta_pool: SqlitePool) -> Self {
        let vault = CredentialVault::new(&config.secret_key);
        let sqlite_policy =
            SqlitePathPolicy::new(config.data_dir.clone(), config.sqlite_root.clone());
        let connections =
            ConnectionRepo::new(meta_pool.clone(), vault.clone(), sqlite_policy.clone());
        let queries = QueryWorkspaceRepo::new(meta_pool.clone());
        let presets = PresetRepo::new(meta_pool.clone());
        let jobs = JobRepo::new(meta_pool.clone());
        let backups = BackupRepo::new(meta_pool.clone(), vault.clone());
        let extensions = ExtensionRegistry::community_default(meta_pool.clone());
        let drivers = DriverRegistry::new(TunnelManager::new(), sqlite_policy, meta_pool.clone());
        let job_manager = JobManager::new(
            jobs,
            connections.clone(),
            presets.clone(),
            drivers.clone(),
            backups.clone(),
            extensions.clone(),
            config.data_dir.clone(),
            vault.clone(),
        );
        let cron_backups = CronBackupService::new(backups.clone(), job_manager.clone());
        let lock_manager = LockManager::new(meta_pool.clone());
        let unlock_rate_limiter = UnlockRateLimiter::default_limiter();
        let analysis_repo = AnalysisRepo::new(meta_pool.clone());
        let analysis_service = DatabaseAnalysisService::new(
            connections.clone(),
            drivers.clone(),
            analysis_repo.clone(),
        );

        Self {
            config,
            meta_pool,
            vault,
            connections,
            queries,
            presets,
            backups,
            extensions,
            job_manager,
            cron_backups,
            drivers,
            lock_manager,
            unlock_rate_limiter,
            analysis_repo,
            analysis_service,
        }
    }
}
