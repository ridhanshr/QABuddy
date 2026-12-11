/**
 * Tauri bridge — implements the `DesktopApi` interface against the Rust backend
 * using `@tauri-apps/api`'s `invoke`/`listen`, and assigns it to
 * `window.qaBuddy` so the existing renderer code (which calls `window.qaBuddy.*`)
 * works unchanged after the Electron → Tauri migration.
 *
 * Each method maps 1:1 to a `#[tauri::command]` in `src-tauri/src/commands/`.
 * Push events are delivered via Tauri event channels whose names match the old
 * Electron IPC channels (`rag-progress`, `uqa-reminder-pushed`, …).
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import type {
  AppBootstrap,
  AppConfig,
  AutoUqaGeneratedPayload,
  DbTeSummary,
  BugFormDraft,
  BugPreview,
  BulkOperationResult,
  ChatHistoryMessage,
  ChatResponse,
  ConfluenceParseProgress,
  ConfluenceSyncProgress,
  ConfluenceTestImportEntry,
  ConnectionStatus,
  DashboardDigest,
  DocumentReviewSummary,
  DocumentReviewProgress,
  DefectCreateDraft,
  DefectRecord,
  DefectRepositoryStats,
  DuplicateCandidate,
  DuplicateRelation,
  ExtractedTestCase,
  ExtractedTestCaseResult,
  ExtractionDepth,
  FetchTestStepsResult,
  JiraBoard,
  JiraIssueSummary,
  BRDGenerationRequest,
  BRDGenerationResult,
  BRDTestCase,
  BrdChunkProgress,
  BitbucketGenerateProgress,
  DefectCreateProgress,
  ExecutionMonitoringData,
  JiraProject,
  JiraProjectSource,
  SemanticSearchResult,
  TestExecution,
  TestPlan,
  JiraSprint,
  JiraStatus,
  JiraUser,
  ManualTestCase,
  OcrResult,
  ParseConfluenceEntriesOptions,
  ParseConfluenceEntriesResult,
  ProjectInsightRequest,
  RagIndexProgress,
  RagStats,
  QaClassifiedElement,
  QaWorkflowApi,
  QaCoverageApi,
  QaContextPreview,
  QaSourceSelection,
  QaSourcesReport,
  QaDocumentTypeOption,
  QaDraftRequest,
  QaDraftResult,
  QaInputForm,
  QaProjectDocument,
  QaTemplateBaseline,
  QaTemplateElement,
  QaTemplateOption,
  QaTemplateRef,
  SearchFilters,
  StepConflictCheck,
  StepConflictMode,
  SyncToConfluencePayload,
  SyncToConfluenceResult,
  TestCaseExecution,
  UqaConfig,
  UqaIssue,
  UqaSyncProgress,
  UqaTransition,
  UpdateInfo,
  UpdateProgress,
  UpdateTestCasesFromConfluenceResult,
  XrayExecutionDetails,
  XrayExecutionSnapshot,
  XrayFolder,
  DbTestPlan,
  SaveTestPlanInput,
  SaveTestExecutionInput,
  SaveTestRepositoryInput,
  DbTestRepository,
  UqaWithDates,
  SaveUqaProjectInput,
  SaveTestCaseInput,
} from "@shared/types";

/** Subscribe to a Tauri event, returning an unsubscribe function. */
function on<T>(event: string, callback: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | undefined;
  let cancelled = false;
  listen<T>(event, (e) => callback(e.payload))
    .then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {
      /* swallow — event backend may not be registered yet */
    });
  return () => {
    cancelled = true;
    unlisten?.();
  };
}

/** Invoke a command, converting snake_case command names automatically. */
function cmd<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(name, args).catch((err: unknown) => {
    if (err instanceof Error) throw err;
    if (typeof err === "string" && err) throw new Error(err);
    const msg = (err as { message?: unknown } | null)?.message;
    if (typeof msg === "string" && msg) throw new Error(msg);
    throw new Error(typeof err === "string" ? err : String(err ?? "Unknown error"));
  });
}

// ── QA document workflow (FR-015..025). The user's role is resolved by the backend. ──

const qaWorkflowApi: QaWorkflowApi = {
  qaWfRegisterDraft: (user, request) => cmd("qa_wf_register_draft", { user, request }),
  qaWfList: (user, projectId) => cmd("qa_wf_list", { user, projectId }),
  qaWfGet: (user, documentId) => cmd("qa_wf_get", { user, documentId }),
  qaWfAudit: (user, documentId) => cmd("qa_wf_audit", { user, documentId }),
  qaWfDecide: (user, documentId, fieldId, decision) => cmd("qa_wf_decide", { user, documentId, fieldId, decision }),
  qaWfTransition: (user, documentId, transition, comment) => cmd("qa_wf_transition", { user, documentId, transition, comment }),
  qaWfSetTarget: (user, documentId, pageId, spaceKey) => cmd("qa_wf_set_target", { user, documentId, pageId, spaceKey }),
  qaWfReview: (user, documentId, requirements, testCases, requireEvidence) =>
    cmd("qa_wf_review", { user, documentId, requirements, testCases, requireEvidence }),
  qaWfCoverage: (user, documentId, requirements, testCases) => cmd("qa_wf_coverage", { user, documentId, requirements, testCases }),
  qaWfPublish: (user, documentId) => cmd("qa_wf_publish", { user, documentId }),
  qaWfCancelPublication: (user, documentId) => cmd("qa_wf_cancel_publication", { user, documentId }),
  qaWfRemoteDiff: (user, documentId) => cmd("qa_wf_remote_diff", { user, documentId }),
  qaWfRebase: (user, documentId) => cmd("qa_wf_rebase", { user, documentId }),
  qaWfDemoStart: (user) => cmd("qa_wf_demo_start", { user }),
};

const qaCoverageApi: QaCoverageApi = {
  qaCovAnalyze: (input) => cmd("qa_cov_analyze", { input }),
  qaCovCancel: (runId) => cmd("qa_cov_cancel", { runId }),
  qaCovDiscover: (anchorPage) => cmd("qa_cov_discover", { anchorPage }),
  qaCovLoadState: (project, sitPageId) => cmd("qa_cov_load_state", { project, sitPageId }),
  qaCovSaveOverride: (project, sitPageId, testCaseNo, path, level) => cmd("qa_cov_save_override", { project, sitPageId, testCaseNo, path, level }),
  qaCovAddSuggestion: (project, sitPageId, suggestion) => cmd("qa_cov_add_suggestion", { project, sitPageId, suggestion }),
  qaCovRemoveSuggestion: (project, sitPageId, key) => cmd("qa_cov_remove_suggestion", { project, sitPageId, key }),
};

// ── The DesktopApi implementation ───────────────────────────────────────

const api = {
  ...qaWorkflowApi,
  ...qaCoverageApi,
  // Bootstrap / config
  bootstrap: () => cmd<AppBootstrap>("bootstrap"),
  saveConfig: (config: AppConfig) => cmd<AppConfig>("save_config", { config }),
  testConnections: () => cmd<ConnectionStatus>("test_connections"),
  healthcheck: () => cmd<unknown>("healthcheck"),

  // Dashboard
  getDashboard: (options?: { skipInsight?: boolean; readyForQaIssueType?: string }) =>
    cmd<DashboardDigest>("get_dashboard", { skipInsight: options?.skipInsight ?? false, readyForQaIssueType: options?.readyForQaIssueType }),
  getProjectInsight: (request: ProjectInsightRequest) =>
    cmd<string>("get_project_insight", { request }),

  // Chat assistant
  askAssistant: (prompt: string, history?: ChatHistoryMessage[]) =>
    cmd<ChatResponse>("ask_assistant", { prompt, history: history ?? [] }),
  polishBugReport: (draft: BugFormDraft) => cmd<BugPreview>("polish_bug_report", { draft }),
  createBug: (draft: BugFormDraft, preview: BugPreview) =>
    cmd<{ key: string; url: string }>("create_bug", { draft, preview }),
  createDefectIssue: (draft: DefectCreateDraft) =>
    cmd<{ key: string; url: string }>("create_defect_issue", { draft }),

  // Test-case extraction
  extractTestCases: (url: string, depth: ExtractionDepth) =>
    cmd<ExtractedTestCaseResult>("extract_test_cases", { url, depth }),
  createTestCases: (cases: ExtractedTestCase[]) =>
    cmd<{ created: Array<{ key: string; url: string }> }>("create_test_cases", { cases }),
  createManualTestCases: (cases: ManualTestCase[], assignee?: string) =>
    cmd<{ created: Array<{ key: string; url: string }> }>("create_manual_test_cases", { cases, assignee }),
  organizeTestsIntoXray: (source: string, folderPath: string, projectKey: string) =>
    cmd<{ count: number }>("organize_tests_into_xray", { source, folderPath, projectKey }),
  getXrayFolders: (projectKey: string) => cmd<XrayFolder[]>("get_xray_folders", { projectKey }),
  getXrayFolderIssues: (projectKey: string, folderId: number, folderPath?: string) =>
    cmd<{ key: string; summary: string }[]>("get_xray_folder_issues", { projectKey, folderId, folderPath: folderPath || null }),
  addTestsToExecution: (execKey: string, testKeys: string[]) =>
    cmd<void>("add_tests_to_execution", { execKey, testKeys }),
  copyTestsToExecution: (sourceKey: string, targetKey: string) =>
    cmd<[number, number, string[]]>("copy_tests_to_execution", { sourceKey, targetKey }),
  checkTestSteps: (entries: ConfluenceTestImportEntry[]) =>
    cmd<StepConflictCheck>("check_test_steps", { entries }),
  fetchTestSteps: (issueKey: string) =>
    cmd<FetchTestStepsResult | null>("fetch_test_steps", { issueKey }),
  pushEntryToJira: (input: { issueKey: string; steps: string; expectedResult: string; inputData: string; category: string }) =>
    cmd<void>("push_entry_to_jira", { input }),
  updateTestCasesFromConfluence: (entries: ConfluenceTestImportEntry[], mode?: StepConflictMode) =>
    cmd<UpdateTestCasesFromConfluenceResult>("update_test_cases_from_confluence", {
      entries,
      mode: mode ?? "replace",
    }),
  onUpdateProgress: (callback: (progress: UpdateProgress) => void) =>
    on<UpdateProgress>("update-progress", callback),
  findTestCasesByJql: (jql: string, maxResults: number) =>
    cmd<JiraIssueSummary[]>("find_issues_by_jql", { jql, maxResults }),
  semanticSearchTestCases: (query: string, projectKey: string) =>
    cmd<SemanticSearchResult[]>("semantic_search_test_cases", { query, projectKey }),
  findTestCaseDuplicateCandidates: (projectKey: string, candidates: { title: string; folderPath?: string }[]) =>
    cmd<{ title: string; matches: { key: string; summary: string; score: number }[] }[]>(
      "find_test_case_duplicate_candidates",
      { projectKey, candidates }
    ),

  // Confluence sync
  syncToConfluence: (pageId: string, payload: SyncToConfluencePayload) =>
    cmd<SyncToConfluenceResult>("sync_to_confluence", { pageId, payload }),
  reviewDocument: (pageId: string, jiraProjectKey: string) =>
    cmd<DocumentReviewSummary>("review_document", { pageId, jiraProjectKey }),
  onDocumentReviewProgress: (callback: (progress: DocumentReviewProgress) => void) =>
    on<DocumentReviewProgress>("document-review-progress", callback),
  parseConfluenceEntries: (pageId: string, options?: ParseConfluenceEntriesOptions) =>
    cmd<ParseConfluenceEntriesResult>("parse_confluence_entries", {
      pageId,
      options: {
        debug: options?.debug ?? false,
        includeImages: options?.includeImages ?? false,
        includeJiraServerId: options?.includeJiraServerId ?? false,
      },
    }),

  // RAG
  ragIndexConfluence: (spaceKey: string, projectId?: string) =>
    cmd<{ indexed: number; skipped: number }>("rag_index_confluence", { spaceKey, projectId: projectId ?? null }),
  ragIndexJira: (projectKey: string, projectId?: string) =>
    cmd<{ indexed: number; skipped: number }>("rag_index_jira", { projectKey, projectId: projectId ?? null }),
  ragSearch: (query: string, projectId: string) =>
    cmd<{ content: string; sourceTitle: string; sourceUrl: string; score: number }[]>(
      "rag_search",
      { query, projectId }
    ),
  ragGetStats: () => cmd<RagStats>("rag_get_stats"),
  ragClearIndex: (source?: "confluence" | "jira") =>
    cmd<void>("rag_clear_index", { source: source ?? null }),
  ragClearBitbucket: () =>
    cmd<{ removed: number; pruned: number }>("rag_clear_bitbucket"),
  // QA documentation assistant
  qaListProjects: () => cmd<string[]>("qa_list_projects"),
  qaSelectProject: (projectId: string) => cmd<string>("qa_select_project", { projectId }),
  qaGetProject: () => cmd<string | null>("qa_get_project"),
  qaSuggestDocumentId: (projectId: string, documentType: string) => cmd<string>("qa_suggest_document_id", { projectId, documentType }),
  qaListDocuments: () => cmd<QaProjectDocument[]>("qa_list_documents"),
  qaListDocumentTypes: () => cmd<QaDocumentTypeOption[]>("qa_list_document_types"),
  qaListTemplates: () => cmd<QaTemplateOption[]>("qa_list_templates"),
  qaLoadTemplate: (template: QaTemplateRef) => cmd<QaTemplateBaseline>("qa_load_template", { template }),
  qaParsePage: (pageId: string) => cmd<QaTemplateElement[]>("qa_parse_page", { pageId }),
  qaClassifyTemplate: (template: QaTemplateRef, pageId: string) =>
    cmd<QaClassifiedElement[]>("qa_classify_template", { template, pageId }),
  qaPrepareSources: (sources: QaSourceSelection) => cmd<QaSourcesReport>("qa_prepare_sources", { sources }),
  qaContextPreview: (request: QaDraftRequest) => cmd<QaContextPreview>("qa_context_preview", { request }),
  qaGenerateDraft: (request: QaDraftRequest) => cmd<QaDraftResult>("qa_generate_draft", { request }),
  qaInputsGet: () => cmd<QaInputForm>("qa_inputs_get"),
  qaInputsSave: (values: Record<string, string>) => cmd<QaInputForm>("qa_inputs_save", { values }),
  onRagProgress: (callback: (progress: RagIndexProgress) => void) =>
    on<RagIndexProgress>("rag-progress", callback),
  onConfluenceParseProgress: (callback: (progress: ConfluenceParseProgress) => void) =>
    on<ConfluenceParseProgress>("confluence-parse-progress", callback),
  onConfluenceSyncProgress: (callback: (progress: ConfluenceSyncProgress) => void) =>
    on<ConfluenceSyncProgress>("confluence-sync-progress", callback),

  // Jira metadata
  getJiraProjects: () => cmd<JiraProject[]>("get_jira_projects"),
  getJiraBoards: (projectKey: string) => cmd<JiraBoard[]>("get_jira_boards", { projectKey }),
  getJiraSprints: (boardId: number) => cmd<JiraSprint[]>("get_jira_sprints", { boardId }),
  getJiraStatuses: () => cmd<JiraStatus[]>("get_jira_statuses"),
  getJiraIssueTypes: () => cmd<string[]>("get_jira_issue_types"),
  getJiraUsers: (projectKey: string) => cmd<JiraUser[]>("get_jira_users", { projectKey }),
  getJiraLabels: () => cmd<string[]>("get_jira_labels"),
  getJiraCustomFields: () =>
    cmd<{ id: string; name: string; type: string; isCustom: boolean }[]>("get_jira_custom_fields"),
  findIssuesByJql: (jql: string, maxResults: number) =>
    cmd<JiraIssueSummary[]>("find_issues_by_jql", { jql, maxResults }),

  // Bulk operations
  bulkTransition: (issueKeys: string[], transitionId: string) =>
    cmd<BulkOperationResult>("bulk_transition", { issueKeys, transitionId }),
  bulkAssign: (issueKeys: string[], assigneeAccountId: string) =>
    cmd<BulkOperationResult>("bulk_assign", { issueKeys, assigneeAccountId }),
  bulkAddLabels: (issueKeys: string[], labels: string[]) =>
    cmd<BulkOperationResult>("bulk_add_labels", { issueKeys, labels }),
  bulkMoveToXrayFolder: (issueKeys: string[], folderPath: string) =>
    cmd<BulkOperationResult>("bulk_move_to_xray_folder", { issueKeys, folderPath }),
  getXrayExecutionDetails: (execKey: string) =>
    cmd<XrayExecutionDetails>("get_xray_execution_details", { execKey }),
  getXrayExecutionHistory: (execKey: string) =>
    cmd<XrayExecutionSnapshot[]>("get_xray_execution_history", { execKey }),
  injectExecutionReport: (targetIssueKey: string, execKey: string, snapshots: XrayExecutionSnapshot[]) =>
    cmd<void>("inject_execution_report", { targetIssueKey, execKey, snapshots }),

  // Ollama
  getOllamaModels: (endpoint: string) => cmd<string[]>("get_ollama_models", { endpoint }),

  // Logging / executions / files
  getLogs: () => cmd<unknown[]>("get_logs"),
  saveLogs: (logs: unknown[]) => cmd<void>("save_logs", { logs }),
  recordExecution: (execution: TestCaseExecution) =>
    cmd<void>("record_execution", { execution }),
  getExecutionHistory: (testCaseId?: string) =>
    cmd<TestCaseExecution[]>("get_execution_history", { testCaseId: testCaseId ?? null }),
  getExecutionStats: () =>
    cmd<{ totalExecutions: number; totalPassed: number; totalFailed: number; passRate: number }>(
      "get_execution_stats"
    ),
  readLocalFile: (filePath: string, baseDir?: string) =>
    cmd<{ name: string; data: string }>("read_local_file", { filePath, baseDir: baseDir ?? null }),
  getDirectoryName: (filePath: string) => cmd<string>("get_directory_name", { filePath }),

  // External / misc
  openExternal: (url: string) => open(url),
  cancelRequest: (requestId: string) => {
    void invoke("cancel_request", { requestId });
  },
  onExtractionProgress: (callback: (msg: string) => void) =>
    on<string>("extraction-progress", callback),
  onBrdChunkProgress: (callback: (progress: BrdChunkProgress) => void) =>
    on<BrdChunkProgress>("brd-chunk-progress", callback),
  onBitbucketGenerateProgress: (callback: (progress: BitbucketGenerateProgress) => void) =>
    on<BitbucketGenerateProgress>("bitbucket-generate-progress", callback),
  onDefectCreateProgress: (callback: (progress: DefectCreateProgress) => void) =>
    on<DefectCreateProgress>("defect-create-progress", callback),

  // ── BRD / Test Case Manager ─────────────────────────────────────────
  generateTestCasesFromBRD: (request: BRDGenerationRequest) =>
    cmd<BRDGenerationResult>("generate_test_cases_from_brd", { request }),
  getGeneratedTestCases: (testExecutionId: string) =>
    cmd<BRDTestCase[]>("get_generated_test_cases", { testExecutionId }),
  updateBRDTestCase: (testCase: BRDTestCase) =>
    cmd<BRDTestCase>("update_brd_test_case", { testCase }),
  deleteBRDTestCase: (id: string) => cmd<void>("delete_brd_test_case", { id }),
  syncBRDTestCasesToJira: (testExecutionId: string, projectKey: string, folderPath?: string) =>
    cmd<{ success: number; failed: number; errors: string[] }>("sync_brd_test_cases_to_jira", {
      testExecutionId,
      projectKey,
      folderPath: folderPath ?? null,
    }),

  // ── BRD / Test Cycle Manager ────────────────────────────────────────
  getTestPlans: () => cmd<TestPlan[]>("get_test_plans"),
  createTestPlan: (uqaKey: string, phase: string, name: string, description: string, projectKey: string) =>
    cmd<TestPlan>("create_test_plan", { uqaKey, phase, name, description, projectKey }),
  updateTestPlan: (plan: TestPlan) => cmd<TestPlan>("update_test_plan", { plan }),
  deleteTestPlan: (id: string) => cmd<void>("delete_test_plan", { id }),
  syncTestPlanToJira: (planId: string) =>
    cmd<{ key: string; url: string } | null>("sync_test_plan_to_jira", { planId }),
  getTestExecutions: (testPlanId?: string) =>
    cmd<TestExecution[]>("get_test_executions", { testPlanId: testPlanId ?? null }),
  createTestExecution: (testPlanId: string, assignee: string, name: string, projectKey: string, featureName: string) =>
    cmd<TestExecution>("create_test_execution", { testPlanId, assignee, name, projectKey, featureName }),
  updateTestExecution: (execution: TestExecution) =>
    cmd<TestExecution>("update_test_execution", { execution }),
  deleteTestExecution: (id: string) => cmd<void>("delete_test_execution", { id }),
  syncTestExecutionToJira: (executionId: string) =>
    cmd<{ key: string; url: string } | null>("sync_test_execution_to_jira", { executionId }),
  getExecutionMonitoringData: (testExecutionId?: string) =>
    cmd<ExecutionMonitoringData[]>("get_execution_monitoring_data", {
      testExecutionId: testExecutionId ?? null,
    }),

  // ── Updates ──────────────────────────────────────────────────────────
  checkForUpdates: () => cmd<UpdateInfo>("check_for_updates"),
  getUpdateStatus: () => cmd<UpdateInfo | null>("get_update_status"),
  onUpdateStatusPushed: (callback: (info: UpdateInfo) => void) =>
    on<UpdateInfo>("update-status-pushed", callback),
  downloadAndInstallUpdate: () => cmd<void>("download_and_install_update"),
  onDownloadProgress: (callback: (progress: { progress: number; downloaded: number; total: number }) => void) =>
    on<{ progress: number; downloaded: number; total: number }>("download-progress", callback),

  // ── UQA ──────────────────────────────────────────────────────────────
  getUqaIssues: () => cmd<UqaIssue[]>("get_uqa_issues"),
  getUqaTransitions: (issueKey: string) =>
    cmd<UqaTransition[]>("get_uqa_transitions", { issueKey }),
  appendUqaEntry: (issueKey: string, date: string, phase: string, activity: string) =>
    cmd<void>("append_uqa_entry", { issueKey, date, phase, activity }),
  appendUqaEntryWithNotes: (issueKey: string, date: string, activity: string, notes: string) =>
    cmd<void>("append_uqa_entry_with_notes", { issueKey, date, activity, notes }),
  transitionUqaIssue: (issueKey: string, transitionId: string) =>
    cmd<void>("transition_uqa_issue", { issueKey, transitionId }),
  updateUqaProjectStatus: (uqaKey: string, status: string) =>
    cmd<void>("update_uqa_project_status", { uqaKey, status }),
  autoGenerateUqaNotes: (issueKey: string) =>
    cmd<AutoUqaGeneratedPayload>("auto_generate_uqa_notes", { issueKey }),
  getUqaDbExecutionSummary: (uqaKey: string) =>
    cmd<DbTeSummary[]>("get_uqa_db_execution_summary", { uqaKey }),
  onUqaReminder: (callback: (issueKey: string, summary: string) => void) =>
    on<{ issueKey: string; summary: string }>("uqa-reminder-pushed", (p) =>
      callback(p.issueKey, p.summary)
    ),
  checkUqaOnStartup: () => cmd<UqaIssue[]>("check_uqa_on_startup"),
  getUqaField: () =>
    cmd<{ id: string; name: string; type: string; isCustom: boolean } | null>("get_uqa_field"),
  updateUqaSchedule: (config: UqaConfig) => cmd<void>("update_uqa_schedule", { config }),
  getUqaSchedule: () => cmd<UqaConfig>("get_uqa_schedule"),
  getUqaIssuesFromStore: () => cmd<UqaIssue[]>("get_uqa_issues_from_store"),
  syncUqaIssues: () => cmd<UqaIssue[]>("sync_uqa_issues"),
  onUqaSyncProgress: (callback: (progress: UqaSyncProgress) => void) =>
    on<UqaSyncProgress>("uqa-sync-progress", callback),

  // ── Defect Repository ────────────────────────────────────────────────
  getDefectSources: (username: string, displayName: string) => cmd<JiraProjectSource[]>("get_defect_sources", { username, displayName }),
  saveDefectSource: (source: JiraProjectSource) =>
    cmd<JiraProjectSource[]>("save_defect_source", { source }),
  deleteDefectSource: (id: string) => cmd<JiraProjectSource[]>("delete_defect_source", { id }),
  syncDefectSource: (projectKey: string) =>
    cmd<{ indexed: number; skipped: number }>("sync_defect_source", { projectKey }),
  findDefectDuplicateCandidates: (filters: SearchFilters) =>
    cmd<DuplicateCandidate[]>("find_defect_duplicate_candidates", { filters }),
  searchDefects: (filters: SearchFilters) =>
    cmd<{ candidates: DuplicateCandidate[]; defects: DefectRecord[] }>("search_defects", { filters }),
  getDefect: (id: string) => cmd<DefectRecord | null>("get_defect", { id }),
  getDefectDuplicateRelations: (defectId: string) =>
    cmd<DuplicateRelation[]>("get_defect_duplicate_relations", { defectId }),
  markDuplicateDefect: (relation: Omit<DuplicateRelation, "id" | "createdAt">) =>
    cmd<DuplicateRelation>("mark_duplicate_defect", { relation }),
  removeDuplicateDefectLink: (id: string) => cmd<void>("remove_duplicate_defect_link", { id }),
  getDefectStats: () => cmd<DefectRepositoryStats>("get_defect_stats"),
  reindexAllDefects: () => cmd<void>("reindex_all_defects"),
  syncDefectToDb: (defectKey: string, judulDefect: string, tpJiraKey?: string) => cmd<void>("sync_defect_to_db", { defectKey, judulDefect, tpJiraKey: tpJiraKey || null }),
  checkDefectsInDb: (defectKeys: string[]) => cmd<string[]>("check_defects_in_db", { defectKeys }),
  getCurrentUser: () => cmd<Record<string, unknown>>("get_current_user", {}),
  loginUser: (pn: string, password: string) => cmd<{ success: boolean; role: string | null; jira_api_token: string | null; confluence_api_token: string | null; message: string }>("login_user", { pn, password }),
  registerUser: (pn: string, password: string, role: string) => cmd<{ success: boolean; role: string | null; message: string }>("register_user", { pn, password, role }),
  updateUserTokens: (pn: string, jiraApiToken: string, confluenceApiToken: string) => cmd<void>("update_user_tokens", { pn, jiraApiToken, confluenceApiToken }),
  getUqaFormMetadata: (pn: string) => cmd<import("@shared/types").UqaFormMetadata>("get_uqa_form_metadata", { pn }),
  searchJiraUsers: (pn: string, query: string) => cmd<import("@shared/types").JiraUserOption[]>("search_jira_users", { pn, query }),
  createUqaTicket: (pn: string, input: import("@shared/types").CreateUqaTicketInput, confirmed: boolean) =>
    cmd<import("@shared/types").CreateUqaTicketResult>("create_uqa_ticket", { pn, input, confirmed }),
  saveUqaTicketToDb: (pn: string, ticket: import("@shared/types").SaveUqaTicketInput) =>
    cmd<void>("save_uqa_ticket_to_db", { pn, ticket }),
  getMyUqaProjects: (username: string, displayName: string) => cmd<import("@shared/types").MonitoringUqaProject[]>("get_my_uqa_projects", { username, displayName }),
  getMyTestExecutions: (username: string, displayName: string) => cmd<import("@shared/types").MonitoringTestExecution[]>("get_my_test_executions", { username, displayName }),
  getTeByProjectPrefix: (projectPrefix: string) => cmd<import("@shared/types").MonitoringTestExecution[]>("get_te_by_project_prefix", { projectPrefix }),
  getMyTestCasesByExecution: (teJiraKey: string, username: string, displayName?: string) => cmd<import("@shared/types").MonitoringTestCase[]>("get_my_test_cases_by_execution", { teJiraKey, username, displayName }),
  getTestCasesByTeKey: (teJiraKey: string) => cmd<import("@shared/types").MonitoringTestCase[]>("get_test_cases_by_te_key", { teJiraKey }),
  fetchTcDetailsBatch: (tcKeys: string[]) => cmd<FetchTestStepsResult[]>("fetch_tc_details_batch", { tcKeys }),
  updateTestRunStatus: (teKey: string, tcKey: string, status: string) => cmd<void>("update_test_run_status", { teKey, tcKey, status }),
  updateTestCaseRunStatus: (tcKey: string, teJiraKey: string, testRunStatus: string, executedBy: string) => cmd<void>("update_test_case_run_status", { tcKey, teJiraKey, testRunStatus, executedBy }),
  updateTestRunAssignee: (teKey: string, tcKey: string, assignee: string) => cmd<void>("update_test_run_assignee", { teKey, tcKey, assignee }),
  updateTestCaseAssignee: (tcKey: string, teJiraKey: string, assignee: string) => cmd<void>("update_test_case_assignee", { tcKey, teJiraKey, assignee }),
  updateTestExecutionStatus: (teJiraKey: string, executionStatus: string) => cmd<void>("update_test_execution_status", { teJiraKey, executionStatus }),
  getTestCaseTitles: (tcKeys: string[]) => cmd<Record<string, string>>("get_test_case_titles", { tcKeys }),

  // ── OCR ──────────────────────────────────────────────────────────────
  ocrExtractFromFile: (filePath: string) =>
    cmd<OcrResult | null>("ocr_extract_from_file", { filePath }),

  // ── Central Database ──────────────────────────────────────────────────
  checkDbConnection: () => cmd<string>("check_db_connection"),
  saveUqaTestPlan: (input: SaveTestPlanInput) =>
    cmd<void>("save_uqa_test_plan", { input }),
  getDbTestPlans: () => cmd<DbTestPlan[]>("get_db_test_plans"),
  getTestPlansByProjectPrefix: (projectKey: string) => cmd<DbTestPlan[]>("get_test_plans_by_project_prefix", { projectKey }),
  checkTestPlansInDb: (tpKeys: string[]) =>
    cmd<string[]>("check_test_plans_in_db", { tpKeys }),
  reconcileTestPlansDeleted: (uqaKey: string, liveTpKeys: string[]) =>
    cmd<number>("reconcile_test_plans_deleted", { uqaKey, liveTpKeys }),
  saveTestExecutions: (executions: SaveTestExecutionInput[]) =>
    cmd<void>("save_test_executions", { executions }),
  checkTestExecutionsInDb: (teKeys: string[]) =>
    cmd<string[]>("check_test_executions_in_db", { teKeys }),
  reconcileTestExecutionsDeleted: (tpJiraKey: string, liveTeKeys: string[]) =>
    cmd<number>("reconcile_test_executions_deleted", { tpJiraKey, liveTeKeys }),
  saveTestRepositories: (repositories: SaveTestRepositoryInput[]) =>
    cmd<void>("save_test_repositories", { repositories }),
  getTestRepositoriesInDb: () =>
    cmd<DbTestRepository[]>("get_test_repositories_in_db"),
  fetchUqaWithDates: () =>
    cmd<UqaWithDates[]>("fetch_uqa_with_dates"),
  saveUqaProjects: (projects: SaveUqaProjectInput[]) =>
    cmd<void>("save_uqa_projects", { projects }),
  reconcileUqaProjectsDeleted: (fetchedKeys: string[]) =>
    cmd<number>("reconcile_uqa_projects_deleted", { fetchedKeys }),
  resyncUqaProject: (project: SaveUqaProjectInput) =>
    cmd<void>("resync_uqa_project", { project }),
  checkUqaProjectsInDb: (uqaKeys: string[]) =>
    cmd<string[]>("check_uqa_projects_in_db", { uqaKeys }),
  saveTestCases: (cases: SaveTestCaseInput[]) =>
    cmd<void>("save_test_cases", { cases }),
  syncExecutionTestsToDb: (execKey: string) =>
    cmd<{ count: number; truncated: boolean }>("sync_execution_tests_to_db", { execKey }),

  // ── Bitbucket Self-Hosted API ───────────────────────────────────────
  getBitbucketPrDetails: (prUrlOrId: string) =>
    cmd<import("@shared/types").BitbucketDiffSummary>("get_bitbucket_pr_details", { prUrlOrId }),
  fetchBitbucketDiff: (prUrlOrId: string) =>
    cmd<string>("fetch_bitbucket_diff", { prUrlOrId }),
  generateTestScenariosFromBitbucket: (request: import("@shared/types").BitbucketGenerateRequest) =>
    cmd<import("@shared/types").BitbucketGenerateResponse>("generate_test_scenarios_from_bitbucket", { request }),
  syncBitbucketScenariosToJira: (request: import("@shared/types").BitbucketSyncScenariosRequest) =>
    cmd<import("@shared/types").BitbucketSyncScenariosResponse>("sync_bitbucket_scenarios_to_jira", { request }),
  explainBitbucketCode: (request: import("@shared/types").BitbucketExplainRequest) =>
    cmd<import("@shared/types").BitbucketExplainResponse>("explain_bitbucket_code", { request }),
};

export type TauriApi = typeof api;

/**
 * Install the Tauri-backed `DesktopApi` onto `window.qaBuddy`. Must run before
 * the React app mounts. No-op when not inside Tauri (e.g. plain browser dev).
 */
export async function installTauriApi(): Promise<void> {
  const w = window as unknown as { qaBuddy?: unknown };
  if (w.qaBuddy) {
    // Already installed (HMR) or running under Electron preload.
    return;
  }
  w.qaBuddy = api;
}
