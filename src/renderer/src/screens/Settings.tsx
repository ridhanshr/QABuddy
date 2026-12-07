import React from "react";
import { useApp } from "../context/AppContext";
import { isModelInstalled, modelChoices } from "@shared/types";

import jiraIcon from "../assets/jira.png";
import confluenceIcon from "../assets/confluence.png";

export default function Settings() {
  const {
    loading,
    activeView,
    settingsTab,
    setSettingsTab,
    status,
    config,
    setConfig,
    showJiraToken,
    setShowJiraToken,
    showConfluenceToken,
    setShowConfluenceToken,
    connectionLoading,
    setBanner,
    modelsLoading,
    ollamaModels,
    ollamaModelsError,
    refreshOllamaModels,
    saveAllLoading,
    setSaveAllLoading,
    saveSettings,
    runHealthcheck,
    healthcheckLoading,
    healthcheckResult,
    ragStats,
    ragProgress,
    ragLoading,
    ragSyncSpace,
    setRagSyncSpace,
    ragSyncProject,
    setRagSyncProject,
    handleRagIndexConfluence,
    handleRagIndexJira,
    handleRagClear,
    handleRagClearBitbucket,
    updateInfo,
    updateChecking,
    handleCheckForUpdates,
    downloadingUpdate,
    downloadProgress,
    showDetailedProgress,
    setShowDetailedProgress,
    handleDownloadAndInstall,
  } = useApp();

  if (loading || activeView !== "settings") {
    return null;
  }

  const toErrorMessage = (error: unknown, fallback: string) => {
    if (error instanceof Error && error.message) {
      return error.message;
    }
    return fallback;
  };

  return (
    <section style={{ maxWidth: 800, margin: "0 auto" }}>
      <div className="tab-container" style={{ marginBottom: 24, borderBottom: "1px solid var(--outline-variant)" }}>
        <button 
          className={`tab-btn ${settingsTab === "general" ? "active" : ""}`}
          onClick={() => setSettingsTab("general")}
          type="button"
        >
          <span className="material-symbols" style={{ fontSize: 18 }}>settings</span>
          General Settings
        </button>
        <button 
          className={`tab-btn ${settingsTab === "knowledge-base" ? "active" : ""}`}
          onClick={() => setSettingsTab("knowledge-base")}
          type="button"
        >
          <span className="material-symbols" style={{ fontSize: 18 }}>neurology</span>
          Knowledge Base
        </button>
        <button
          className={`tab-btn ${settingsTab === "updates" ? "active" : ""}`}
          onClick={() => setSettingsTab("updates")}
          type="button"
          style={{ position: "relative" }}
        >
          <span className="material-symbols" style={{ fontSize: 18 }}>system_update</span>
          Updates
          {updateInfo?.updateAvailable && (
            <span
              className="update-badge-dot animate-pulse"
              style={{
                position: "absolute",
                top: 4,
                right: 4, 
                width: 8, 
                height: 8, 
                borderRadius: "50%", 
                background: "var(--error)" 
              }} 
            />
          )}
        </button>
      </div>

      {settingsTab === "general" && (
        <div className="settings-stack">
          {/* Connection Settings Card */}
          <div className="card" style={{ padding: 24 }}>
            <div className="settings-header" style={{ marginBottom: 24 }}>
              <div>
                <h3 style={{ fontSize: 20, fontWeight: 600 }}>Connection Settings</h3>
                <p style={{ fontSize: 14, color: "var(--on-surface-variant)" }}>Configure integrations to Jira and Confluence.</p>
              </div>
            </div>

            <div className="bug-form-fields">
              {/* Jira Section */}
              <div style={{ marginBottom: 16 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                  <h4 style={{ fontSize: 14, fontWeight: 600, color: "var(--primary)" }}>Jira Configuration</h4>
                  <span className={`bug-preview-badge ${status.jira.ok ? "connected" : ""}`} style={{ fontSize: 11, background: status.jira.ok ? "color-mix(in srgb, var(--success) 12%, transparent)" : "var(--surface-container)", color: status.jira.ok ? "var(--success)" : "var(--on-surface-variant)", border: "1px solid currentColor" }}>
                    <span className="tag-dot" style={{ background: status.jira.ok ? "var(--success)" : "var(--font-disabled)", marginRight: 6 }}></span>
                    {status.jira.ok ? "Jira Connected" : "Connection Pending"}
                  </span>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Jira Workspace URL</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, baseUrl: event.target.value } })
                      }
                      placeholder="https://company.atlassian.net"
                      type="url"
                      value={config.jira.baseUrl}
                    />
                  </label>
                  <label>
                    <span>Jira Project Key</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, projectKey: event.target.value } })
                      }
                      placeholder="QA"
                      value={config.jira.projectKey}
                    />
                  </label>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Test Case Issue Type</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, testCaseIssueType: event.target.value } })
                      }
                      placeholder="Test"
                      value={config.jira.testCaseIssueType}
                    />
                  </label>
                  <label>
                    <span>Bug Issue Type</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, bugIssueType: event.target.value } })
                      }
                      placeholder="Bug"
                      value={config.jira.bugIssueType}
                    />
                  </label>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>UQA Jira Project</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, uqaProject: event.target.value } })
                      }
                      placeholder="UQA26"
                      value={config.jira.uqaProject}
                    />
                  </label>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Jira Username / Email</span>
                    <div style={{ position: "relative" }}>
                      <input
                        readOnly
                        value={config.jira.username}
                        style={{ paddingRight: 36, background: "var(--surface-container)", cursor: "not-allowed", color: "var(--on-surface-variant)" }}
                      />
                      <span className="material-symbols" style={{ position: "absolute", right: 10, top: "50%", transform: "translateY(-50%)", fontSize: 16, color: "var(--on-surface-variant)", pointerEvents: "none" }}>lock</span>
                    </div>
                  </label>
                  <label>
                    <span>Jira API Token</span>
                    <div style={{ position: "relative" }}>
                      <input
                        onChange={(event) =>
                          setConfig({ ...config, jira: { ...config.jira, token: event.target.value } })
                        }
                        style={{ width: "100%", paddingRight: 40 }}
                        type={showJiraToken ? "text" : "password"}
                        value={config.jira.token}
                      />
                      <button
                        onClick={() => setShowJiraToken(!showJiraToken)}
                        style={{ position: "absolute", right: 12, top: "50%", transform: "translateY(-50%)", background: "none", border: "none", color: "var(--on-surface-variant)", cursor: "pointer" }}
                        type="button"
                      >
                        <span className="material-symbols" style={{ fontSize: 18 }}>
                          {showJiraToken ? "visibility" : "visibility_off"}
                        </span>
                      </button>
                    </div>
                  </label>
                </div>
                <div className="bug-form-row-2col" style={{ marginTop: 8 }}>
                  <label>
                    <span>Auth Mode</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, jira: { ...config.jira, authMode: event.target.value as "basic" | "bearer" } })
                      }
                      value={config.jira.authMode}
                      style={{ height: 44, width: "100%", borderRadius: 8, border: "1px solid var(--outline-variant)", background: "var(--surface-container-low)", padding: "0 12px" }}
                    >
                      <option value="basic">Basic (Email + Token)</option>
                      <option value="bearer">Bearer (PAT)</option>
                    </select>
                  </label>
                  <label>
                    <span>&nbsp;</span>
                    <div style={{ height: 44 }} />
                  </label>
                </div>
              </div>

              {/* Confluence Section */}
              <div>
                <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                  <h4 style={{ fontSize: 14, fontWeight: 600, color: "var(--primary)" }}>Confluence Configuration</h4>
                  <span className={`bug-preview-badge ${status.confluence.ok ? "connected" : ""}`} style={{ fontSize: 11, background: status.confluence.ok ? "color-mix(in srgb, var(--success) 12%, transparent)" : "var(--surface-container)", color: status.confluence.ok ? "var(--success)" : "var(--on-surface-variant)", border: "1px solid currentColor" }}>
                    <span className="tag-dot" style={{ background: status.confluence.ok ? "var(--success)" : "var(--font-disabled)", marginRight: 6 }}></span>
                    {status.confluence.ok ? "Confluence Connected" : "Connection Pending"}
                  </span>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Confluence URL</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, confluence: { ...config.confluence, baseUrl: event.target.value } })
                      }
                      placeholder="https://company.atlassian.net/wiki"
                      type="url"
                      value={config.confluence.baseUrl}
                    />
                  </label>
                  <label>
                    <span>Space Key</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, confluence: { ...config.confluence, spaceKey: event.target.value } })
                      }
                      placeholder="QA"
                      value={config.confluence.spaceKey}
                    />
                  </label>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Confluence Username / Email</span>
                    <div style={{ position: "relative" }}>
                      <input
                        readOnly
                        value={config.confluence.username}
                        style={{ paddingRight: 36, background: "var(--surface-container)", cursor: "not-allowed", color: "var(--on-surface-variant)" }}
                      />
                      <span className="material-symbols" style={{ position: "absolute", right: 10, top: "50%", transform: "translateY(-50%)", fontSize: 16, color: "var(--on-surface-variant)", pointerEvents: "none" }}>lock</span>
                    </div>
                  </label>
                  <label>
                    <span>Confluence PAT / Token</span>
                    <div style={{ position: "relative" }}>
                      <input
                        onChange={(event) =>
                          setConfig({ ...config, confluence: { ...config.confluence, token: event.target.value } })
                        }
                        style={{ width: "100%", paddingRight: 40 }}
                        type={showConfluenceToken ? "text" : "password"}
                        value={config.confluence.token}
                      />
                      <button
                        onClick={() => setShowConfluenceToken(!showConfluenceToken)}
                        style={{ position: "absolute", right: 12, top: "50%", transform: "translateY(-50%)", background: "none", border: "none", color: "var(--on-surface-variant)", cursor: "pointer" }}
                        type="button"
                      >
                        <span className="material-symbols" style={{ fontSize: 18 }}>
                          {showConfluenceToken ? "visibility" : "visibility_off"}
                        </span>
                      </button>
                    </div>
                  </label>
                </div>
                <div className="bug-form-row-2col" style={{ marginTop: 8 }}>
                  <label>
                    <span>Auth Mode</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, confluence: { ...config.confluence, authMode: event.target.value as "basic" | "bearer" } })
                      }
                      value={config.confluence.authMode}
                      style={{ height: 44, width: "100%", borderRadius: 8, border: "1px solid var(--outline-variant)", background: "var(--surface-container-low)", padding: "0 12px" }}
                    >
                      <option value="basic">Basic (Email + Token)</option>
                      <option value="bearer">Bearer (PAT)</option>
                    </select>
                  </label>
                  <label>
                    <span>&nbsp;</span>
                    <div style={{ height: 44 }} />
                  </label>
                </div>
              </div>

              {/* Bitbucket Section */}
              <div style={{ marginTop: 24, paddingTop: 16, borderTop: "1px dashed var(--outline-variant)" }}>
                <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                  <h4 style={{ fontSize: 14, fontWeight: 600, color: "var(--primary)" }}>Bitbucket Self-Hosted Configuration</h4>
                  <span className="bug-preview-badge" style={{ fontSize: 11, background: config.bitbucket?.baseUrl ? "color-mix(in srgb, var(--success) 12%, transparent)" : "var(--surface-container)", color: config.bitbucket?.baseUrl ? "var(--success)" : "var(--on-surface-variant)", border: "1px solid currentColor" }}>
                    <span className="tag-dot" style={{ background: config.bitbucket?.baseUrl ? "var(--success)" : "var(--font-disabled)", marginRight: 6 }}></span>
                    {config.bitbucket?.baseUrl ? "Bitbucket Configured" : "Not Configured"}
                  </span>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Bitbucket Server URL (Self-Hosted)</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, bitbucket: { ...config.bitbucket, baseUrl: event.target.value } })
                      }
                      placeholder="https://bitbucket.internal.company.com"
                      type="url"
                      value={config.bitbucket?.baseUrl || ""}
                    />
                  </label>
                  <label>
                    <span>Username / User ID</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, bitbucket: { ...config.bitbucket, username: event.target.value } })
                      }
                      placeholder="qa_engineer"
                      value={config.bitbucket?.username || ""}
                    />
                  </label>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>Bitbucket HTTP Access Token</span>
                    <input
                      onChange={(event) =>
                        setConfig({ ...config, bitbucket: { ...config.bitbucket, token: event.target.value } })
                      }
                      placeholder="HTTP Access Token"
                      type="password"
                      value={config.bitbucket?.token || ""}
                    />
                  </label>
                  <label>
                    <span>Default Project Key / Repo Slug</span>
                    <div style={{ display: "flex", gap: 8 }}>
                      <input
                        onChange={(event) =>
                          setConfig({ ...config, bitbucket: { ...config.bitbucket, defaultProjectKey: event.target.value } })
                        }
                        placeholder="PROJ"
                        value={config.bitbucket?.defaultProjectKey || ""}
                        style={{ flex: 1 }}
                      />
                      <input
                        onChange={(event) =>
                          setConfig({ ...config, bitbucket: { ...config.bitbucket, defaultRepoSlug: event.target.value } })
                        }
                        placeholder="repo-slug"
                        value={config.bitbucket?.defaultRepoSlug || ""}
                        style={{ flex: 1 }}
                      />
                    </div>
                  </label>
                </div>
              </div>
            </div>

            <div className="bug-submit-row" style={{ marginTop: 24, display: "flex", gap: 8 }}>
              <button className="secondary-button" onClick={async () => {
                setBanner({ tone: "info", text: "Menguji Jira..." });
                try {
                  await window.qaBuddy.saveConfig(config);
                  const nextStatus = await window.qaBuddy.testConnections();
                  setConfig(config);
                  setBanner({ tone: nextStatus.jira.ok ? "success" : "error", text: nextStatus.jira.ok ? "Jira terhubung." : `Jira gagal: ${nextStatus.jira.message}` });
                } catch (error) {
                  setBanner({ tone: "error", text: toErrorMessage(error, "Gagal menguji Jira.") });
                }
              }} style={{ flex: 1 }} type="button" disabled={connectionLoading}>
                {connectionLoading ? "..." : "Test Jira"}
              </button>
              <button className="secondary-button" onClick={async () => {
                setBanner({ tone: "info", text: "Menguji Confluence..." });
                try {
                  await window.qaBuddy.saveConfig(config);
                  const nextStatus = await window.qaBuddy.testConnections();
                  setBanner({ tone: nextStatus.confluence.ok ? "success" : "error", text: nextStatus.confluence.ok ? "Confluence terhubung." : `Confluence gagal: ${nextStatus.confluence.message}` });
                } catch (error) {
                  setBanner({ tone: "error", text: toErrorMessage(error, "Gagal menguji Confluence.") });
                }
              }} style={{ flex: 1 }} type="button" disabled={connectionLoading}>
                {connectionLoading ? "..." : "Test Confluence"}
              </button>
              <button className="secondary-button" onClick={async () => {
                setBanner({ tone: "info", text: "Menguji Ollama..." });
                try {
                  await window.qaBuddy.saveConfig(config);
                  const nextStatus = await window.qaBuddy.testConnections();
                  setBanner({ tone: nextStatus.ollama.ok ? "success" : "error", text: nextStatus.ollama.ok ? "Ollama terhubung." : `Ollama gagal: ${nextStatus.ollama.message}` });
                } catch (error) {
                  setBanner({ tone: "error", text: toErrorMessage(error, "Gagal menguji Ollama.") });
                }
              }} style={{ flex: 1 }} type="button" disabled={connectionLoading}>
                {connectionLoading ? "..." : "Test Ollama"}
              </button>
            </div>
          </div>

          {/* Local AI Configuration Card */}
          <div className="card" style={{ padding: 24 }}>
            <div className="settings-header" style={{ marginBottom: 24 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                <span className="material-symbols" style={{ color: "var(--primary)" }}>memory</span>
                <div>
                  <h3 style={{ fontSize: 20, fontWeight: 600 }}>Local AI Configuration</h3>
                  <p style={{ fontSize: 14, color: "var(--on-surface-variant)" }}>Manage your local LLM engine.</p>
                </div>
              </div>
              <span className="bug-preview-badge" style={{ background: status.ollama.ok ? "var(--tertiary-container)" : "var(--surface-container)", color: status.ollama.ok ? "var(--primary)" : "var(--on-surface-variant)", border: "1px solid currentColor" }}>
                <span className={`tag-dot ${status.ollama.ok ? "animate-pulse" : ""}`} style={{ background: status.ollama.ok ? "var(--primary)" : "var(--font-disabled)", marginRight: 6 }}></span>
                Ollama {status.ollama.ok ? "Running" : "Offline"}
              </span>
            </div>

            <div className="bug-form-fields">
              <div className="bug-form-row-2col">
                <label>
                  <span>Active Model</span>
                  <select
                    onChange={(event) =>
                      setConfig({ ...config, ollama: { ...config.ollama, model: event.target.value } })
                    }
                    value={config.ollama.model}
                    disabled={modelsLoading}
                  >
                    {modelsLoading ? (
                      <option>Loading models...</option>
                    ) : (
                      <>
                        {/* Show exactly the saved value; empty means not chosen yet. */}
                        {!config.ollama.model && <option value="">-- pilih model --</option>}
                        {modelChoices(ollamaModels, config.ollama.model).map((c) => (
                          <option key={c.value} value={c.value}>{c.label}</option>
                        ))}
                        {ollamaModels.length === 0 && !config.ollama.model && (
                          <option value="" disabled>No models detected. Check Ollama status.</option>
                        )}
                      </>
                    )}
                  </select>
                  {!modelsLoading && !config.ollama.model && (
                    <small style={{ color: "var(--error, #b3261e)" }}>
                      Belum ada model dipilih. Pilih model yang terpasang di Ollama, lalu simpan.
                    </small>
                  )}
                  {!modelsLoading && config.ollama.model && ollamaModels.length > 0 && !isModelInstalled(ollamaModels, config.ollama.model) && (
                    <small style={{ color: "var(--error, #b3261e)" }}>
                      Model "{config.ollama.model}" is not installed in Ollama. Run <code>ollama pull {config.ollama.model}</code> or pick another model here.
                    </small>
                  )}
                </label>
                <label>
                  <span>Local API Endpoint</span>
                  <input
                    onChange={(event) =>
                      setConfig({ ...config, ollama: { ...config.ollama, endpoint: event.target.value } })
                    }
                    value={config.ollama.endpoint}
                  />
                </label>
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 12, marginTop: 8 }}>
                <button type="button" className="secondary-button" onClick={refreshOllamaModels} disabled={modelsLoading}>
                  Refresh models
                </button>
                {!modelsLoading && ollamaModelsError && (
                  <small role="alert" style={{ color: "var(--error, #b3261e)" }}>{ollamaModelsError}</small>
                )}
                {!modelsLoading && !ollamaModelsError && (
                  <small>{ollamaModels.length} model terpasang di Ollama</small>
                )}
              </div>

              <div style={{ marginTop: 16 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 12 }}>
                  <span className="material-symbols" style={{ fontSize: 18, color: "var(--primary)" }}>tune</span>
                  <strong style={{ fontSize: 14 }}>Specialized Models</strong>
                </div>
                <div className="bug-form-row-2col">
                  <label>
                    <span>JQL Model</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, ollama: { ...config.ollama, jqlModel: event.target.value } })
                      }
                      value={config.ollama.jqlModel || ""}
                      disabled={modelsLoading}
                    >
                      <option value="">Use Active Model</option>
                      {modelChoices(ollamaModels, config.ollama.jqlModel || "").map((c) => (
                        <option key={c.value} value={c.value}>{c.label}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    <span>Chat Model</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, ollama: { ...config.ollama, chatModel: event.target.value } })
                      }
                      value={config.ollama.chatModel || ""}
                      disabled={modelsLoading}
                    >
                      <option value="">Use Active Model</option>
                      {modelChoices(ollamaModels, config.ollama.chatModel || "").map((c) => (
                        <option key={c.value} value={c.value}>{c.label}</option>
                      ))}
                    </select>
                  </label>
                </div>
                <div className="bug-form-row-2col" style={{ marginTop: 8 }}>
                  <label>
                    <span>Extraction Model</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, ollama: { ...config.ollama, extractionModel: event.target.value } })
                      }
                      value={config.ollama.extractionModel || ""}
                      disabled={modelsLoading}
                    >
                      <option value="">Use Active Model</option>
                      {modelChoices(ollamaModels, config.ollama.extractionModel || "").map((c) => (
                        <option key={c.value} value={c.value}>{c.label}</option>
                      ))}
                    </select>
                  </label>
                </div>
                <div className="bug-form-row-2col" style={{ marginTop: 8 }}>
                  <label>
                    <span>Embedding Model</span>
                    <select
                      onChange={(event) =>
                        setConfig({ ...config, ollama: { ...config.ollama, defectEmbeddingModel: event.target.value } })
                      }
                      value={config.ollama.defectEmbeddingModel || ""}
                      disabled={modelsLoading}
                    >
                      <option value="">Use RAG Embedding Model</option>
                      {modelChoices(ollamaModels, config.ollama.defectEmbeddingModel || "", true).map((c) => (
                        <option key={c.value} value={c.value}>{c.label}</option>
                      ))}
                    </select>
                  </label>
                  {config.rag && (
                    <label>
                      <span>RAG Embedding Model</span>
                      <select
                        onChange={(event) =>
                          setConfig({ ...config, rag: { ...config.rag!, embeddingModel: event.target.value } })
                        }
                        value={config.rag.embeddingModel}
                        disabled={modelsLoading}
                      >
                        <option value="">-- pilih model --</option>
                        {modelChoices(ollamaModels, config.rag.embeddingModel, true).map((c) => (
                          <option key={c.value} value={c.value}>{c.label}</option>
                        ))}
                      </select>
                    </label>
                  )}
                </div>
              </div>
            </div>

            <div className="bug-preview-placeholder" style={{ marginTop: 24, display: "flex", gap: 12, alignItems: "flex-start", background: "var(--surface-container)", border: "1px solid var(--outline-variant)", fontStyle: "normal", opacity: 1, padding: 16 }}>
              <span className="material-symbols" style={{ fontSize: 20, color: "var(--on-surface-variant)" }}>info</span>
              <div>
                <h4 style={{ fontSize: 12, fontWeight: 500, color: "var(--on-surface)", marginBottom: 4 }}>Model Context Window Limit</h4>
                <p style={{ fontSize: 14, color: "var(--on-surface-variant)" }}>Currently set to 8192 tokens. Large test suites may require chunking before analysis.</p>
              </div>
            </div>

            <div className="bug-submit-row" style={{ marginTop: 24 }}>
              <button 
                className="primary-button" 
                onClick={() => void saveSettings()} 
                style={{ width: "100%", justifyContent: "center" }} 
                type="button"
                disabled={saveAllLoading}
              >
                {saveAllLoading ? (
                  <>
                    <span className="material-symbols rotating" style={{ fontSize: 18, marginRight: 8 }}>sync</span>
                    Saving AI Settings...
                  </>
                ) : (
                  <>
                    <span className="material-symbols" style={{ fontSize: 18, marginRight: 8 }}>save</span>
                    Save AI Settings
                  </>
                )}
              </button>
            </div>
          </div>

          <div className="card" style={{ padding: 24 }}>
            <div className="settings-header" style={{ marginBottom: 16 }}>
              <div>
                <h3 style={{ fontSize: 20, fontWeight: 600 }}>System Healthcheck</h3>
                <p style={{ fontSize: 14, color: "var(--on-surface-variant)" }}>Validasi koneksi, RAG, dan konfigurasi sebelum dipakai.</p>
              </div>
            </div>

            <button
              className="secondary-button"
              onClick={() => void runHealthcheck()}
              type="button"
              disabled={healthcheckLoading}
              style={{ marginBottom: 16 }}
            >
              <span className="material-symbols" style={{ fontSize: 18, marginRight: 6 }}>health_and_safety</span>
              {healthcheckLoading ? "Running..." : "Run Healthcheck"}
            </button>

            {healthcheckResult && (
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))", gap: 12 }}>
                {[
                  { label: "Jira", icon: "check_circle", data: healthcheckResult.jira },
                  { label: "Confluence", icon: "check_circle", data: healthcheckResult.confluence },
                  { label: "Ollama", icon: "check_circle", data: healthcheckResult.ollama },
                  { label: "Knowledge Base (RAG)", icon: "database", data: healthcheckResult.rag },
                  { label: "Config Validation", icon: "settings", data: healthcheckResult.config },
                ].map((item) => {
                  const ok = Boolean(item.data?.ok);
                  const summary = "issues" in item.data && Array.isArray(item.data.issues)
                    ? item.data.issues.join(", ")
                    : "message" in item.data
                      ? item.data.message
                      : "totalChunks" in item.data
                        ? `Chunks: ${item.data.totalChunks}`
                        : ok
                          ? "OK"
                          : "Tidak lolos validasi";
                  return (
                    <div
                      key={item.label}
                      style={{
                        padding: 16,
                        borderRadius: 12,
                        border: "1px solid var(--outline-variant)",
                        background: ok ? "var(--success-container)" : "var(--error-container)",
                        display: "flex",
                        gap: 12,
                        alignItems: "flex-start",
                      }}
                    >
                      <span
                        className="material-symbols"
                        style={{ fontSize: 20, color: ok ? "var(--success)" : "var(--error)", marginTop: 2 }}
                      >
                        {ok ? item.icon : "error"}
                      </span>
                      <div style={{ minWidth: 0 }}>
                        <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 4 }}>{item.label}</div>
                        <div style={{ fontSize: 12, color: "var(--on-surface-variant)", lineHeight: 1.5 }}>
                          {summary}
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {/* General Preferences Card */}
          <div className="card" style={{ padding: 24 }}>
            <h3 style={{ fontSize: 20, fontWeight: 600, marginBottom: 8 }}>General Preferences</h3>
            <p style={{ fontSize: 14, color: "var(--on-surface-variant)", marginBottom: 24 }}>Customize your workspace experience.</p>
            
            <div className="bug-form-row-2col">
              <div>
                <label className="bug-preview-label" style={{ marginBottom: 8, display: "block" }}>Theme</label>
                <div style={{ display: "flex", padding: 4, background: "var(--surface-container-low)", borderRadius: 8, border: "1px solid var(--outline-variant)", width: "fit-content" }}>
                  <button 
                    className={config.preferences.theme === "light" ? "primary-button" : "secondary-button"} 
                    onClick={() => setConfig({ ...config, preferences: { ...config.preferences, theme: "light" } })}
                    style={{ border: config.preferences.theme === "light" ? "" : "none", background: config.preferences.theme === "light" ? "var(--surface-container-lowest)" : "none", color: config.preferences.theme === "light" ? "var(--on-surface)" : "var(--on-surface-variant)", borderColor: "var(--outline-variant)", padding: "6px 16px", fontSize: 12, boxShadow: config.preferences.theme === "light" ? "var(--shadow-sm)" : "none" }} 
                    type="button"
                  >
                    <span className="material-symbols" style={{ fontSize: 18, marginRight: 8 }}>light_mode</span>
                    Light
                  </button>
                  <button 
                    className={config.preferences.theme === "dark" ? "primary-button" : "secondary-button"} 
                    onClick={() => setConfig({ ...config, preferences: { ...config.preferences, theme: "dark" } })}
                    style={{ border: config.preferences.theme === "dark" ? "" : "none", background: config.preferences.theme === "dark" ? "var(--surface-container-lowest)" : "none", color: config.preferences.theme === "dark" ? "var(--on-surface)" : "var(--on-surface-variant)", borderColor: "var(--outline-variant)", padding: "6px 16px", fontSize: 12, boxShadow: config.preferences.theme === "dark" ? "var(--shadow-sm)" : "none" }} 
                    type="button"
                  >
                    <span className="material-symbols" style={{ fontSize: 18, marginRight: 8 }}>dark_mode</span>
                    Dark
                  </button>
                  <button 
                    className={config.preferences.theme === "system" ? "primary-button" : "secondary-button"} 
                    onClick={() => setConfig({ ...config, preferences: { ...config.preferences, theme: "system" } })}
                    style={{ border: config.preferences.theme === "system" ? "" : "none", background: config.preferences.theme === "system" ? "var(--surface-container-lowest)" : "none", color: config.preferences.theme === "system" ? "var(--on-surface)" : "var(--on-surface-variant)", borderColor: "var(--outline-variant)", padding: "6px 16px", fontSize: 12, boxShadow: config.preferences.theme === "system" ? "var(--shadow-sm)" : "none" }} 
                    type="button"
                  >
                    <span className="material-symbols" style={{ fontSize: 18, marginRight: 8 }}>desktop_windows</span>
                    System
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div style={{ marginTop: 32, padding: "0 12px", display: "flex", justifyContent: "flex-end" }}>
            <button 
              className="primary-button" 
              onClick={async () => {
                setSaveAllLoading(true);
                try {
                  await saveSettings();
                } finally {
                  setSaveAllLoading(false);
                }
              }} 
              style={{ padding: "12px 32px", fontSize: 16, borderRadius: 12, boxShadow: "var(--shadow-md)" }}
              type="button"
            >
              {saveAllLoading ? "Memproses..." : "Save All Changes"}
            </button>
          </div>
        </div>
      )}

      {settingsTab === "knowledge-base" && (
        <div className="knowledge-base-stack" style={{ paddingTop: 8 }}>
          <div style={{ marginBottom: 24 }}>
            <p className="text-body-lg">Sinkronkan dokumen dari Confluence & Jira agar Chat Assistant menjawab pertanyaan berdasarkan data internal perusahaan Anda (RAG).</p>
          </div>

          {/* Prerequisite check */}
          {!config.ollama.endpoint && (
            <div className="surface-card" style={{ padding: 20, marginBottom: 24, borderLeft: "4px solid var(--warning)", display: "flex", gap: 12, alignItems: "center" }}>
              <span className="material-symbols" style={{ color: "var(--warning)", fontSize: 24 }}>warning</span>
              <div>
                <strong>Ollama diperlukan</strong>
                <p className="text-body-sm" style={{ margin: 0, opacity: 0.8 }}>Embedding model memerlukan Ollama. Pastikan Ollama berjalan dan model embedding sudah dipilih di Local AI Configuration.</p>
              </div>
            </div>
          )}

          {/* Stats Cards */}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr 1fr 1fr", gap: 16, marginBottom: 24 }}>
            <div className="surface-card" style={{ padding: 20, textAlign: "center" }}>
              <span className="material-symbols" style={{ fontSize: 32, color: "var(--primary)", marginBottom: 8 }}>database</span>
              <div className="text-display" style={{ fontSize: 28 }}>{ragStats?.totalChunks ?? 0}</div>
              <div className="text-body-sm" style={{ opacity: 0.7 }}>Total Chunks</div>
            </div>
            <div className="surface-card" style={{ padding: 20, textAlign: "center" }}>
              <img src={confluenceIcon} alt="Confluence" style={{ width: 28, height: 28, marginBottom: 8 }} />
              <div className="text-display" style={{ fontSize: 28 }}>{ragStats?.confluencePages ?? 0}</div>
              <div className="text-body-sm" style={{ opacity: 0.7 }}>Confluence Pages ({ragStats?.confluenceChunks ?? 0} chunks)</div>
            </div>
            <div className="surface-card" style={{ padding: 20, textAlign: "center" }}>
              <img src={jiraIcon} alt="Jira" style={{ width: 28, height: 28, marginBottom: 8 }} />
              <div className="text-display" style={{ fontSize: 28 }}>{ragStats?.jiraIssues ?? 0}</div>
              <div className="text-body-sm" style={{ opacity: 0.7 }}>Jira Issues ({ragStats?.jiraChunks ?? 0} chunks)</div>
            </div>
            <div className="surface-card" style={{ padding: 20, textAlign: "center" }}>
              <span className="material-symbols" style={{ fontSize: 32, color: "var(--primary)", marginBottom: 8 }}>code_blocks</span>
              <div className="text-display" style={{ fontSize: 28 }}>{ragStats?.bitbucketRepos ?? 0}</div>
              <div className="text-body-sm" style={{ opacity: 0.7 }}>Bitbucket PR Cache ({ragStats?.bitbucketChunks ?? 0} chunks)</div>
            </div>
          </div>

          {/* Stale index warning */}
          {ragStats && ragStats.staleChunks > 0 && (
            <div className="surface-card" style={{ padding: 16, marginBottom: 24, borderLeft: "4px solid var(--warning)", display: "flex", gap: 12, alignItems: "center" }}>
              <span className="material-symbols" style={{ color: "var(--warning)", fontSize: 24 }}>warning</span>
              <p className="text-body-sm" style={{ margin: 0 }}>
                {ragStats.staleChunks} chunk Confluence/Jira diindeks dengan model embedding lama dan tidak dipakai untuk pencarian. Jalankan indeks ulang agar memakai <code>{ragStats.embeddingModel}</code>.
              </p>
            </div>
          )}

          {/* Last sync info */}
          {ragStats && (ragStats.lastConfluenceSync || ragStats.lastJiraSync || ragStats.lastBitbucketSync) && (
            <div className="surface-card" style={{ padding: 16, marginBottom: 24, display: "flex", gap: 24, alignItems: "center", flexWrap: "wrap" }}>
              <span className="material-symbols" style={{ fontSize: 20, opacity: 0.6 }}>schedule</span>
              {ragStats.lastConfluenceSync && (
                <span className="text-body-sm">Confluence sync terakhir: <strong>{new Date(ragStats.lastConfluenceSync).toLocaleString("id-ID")}</strong></span>
              )}
              {ragStats.lastJiraSync && (
                <span className="text-body-sm">Jira sync terakhir: <strong>{new Date(ragStats.lastJiraSync).toLocaleString("id-ID")}</strong></span>
              )}
              {ragStats.lastBitbucketSync && (
                <span className="text-body-sm">Bitbucket cache terakhir: <strong>{new Date(ragStats.lastBitbucketSync).toLocaleString("id-ID")}</strong></span>
              )}
            </div>
          )}

          {/* Progress indicator */}
          {ragProgress && ragLoading && (
            <div className="surface-card" style={{ padding: 20, marginBottom: 24 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                <span className="material-symbols spin" style={{ fontSize: 20, color: "var(--primary)" }}>progress_activity</span>
                <span className="text-body" style={{ fontWeight: 500 }}>{ragProgress.message}</span>
              </div>
              {ragProgress.total > 0 && (
                <div style={{ width: "100%", height: 6, background: "var(--surface-container-high)", borderRadius: 3, overflow: "hidden" }}>
                  <div style={{
                    width: `${Math.round((ragProgress.current / ragProgress.total) * 100)}%`,
                    height: "100%",
                    background: "var(--primary)",
                    borderRadius: 3,
                    transition: "width 0.3s ease",
                  }} />
                </div>
              )}
              {ragProgress.total > 0 && (
                <div className="text-body-sm" style={{ marginTop: 8, opacity: 0.6, textAlign: "right" }}>
                  {ragProgress.current} / {ragProgress.total}
                </div>
              )}
            </div>
          )}

          {/* Action buttons */}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 16, marginBottom: 24 }}>
            <div className="surface-card" style={{ padding: 24 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                <img src={confluenceIcon} alt="Confluence" style={{ width: 24, height: 24 }} />
                <h3 className="text-title" style={{ margin: 0 }}>Confluence Space</h3>
              </div>
              <p className="text-body-sm" style={{ opacity: 0.7, marginBottom: 16 }}>
                Pilih space atau page ID yang ingin diindeks. (Misal: <strong>DEV</strong> atau <strong>1499888245</strong>)
              </p>
              <div style={{ marginBottom: 16 }}>
                <label className="text-body-sm" style={{ display: "block", marginBottom: 4, fontWeight: 500 }}>Target Space Key / Page ID</label>
                <input
                  type="text"
                  className="text-input"
                  value={ragSyncSpace}
                  onChange={(e) => setRagSyncSpace(e.target.value)}
                  placeholder="e.g. DEV atau 1499888245"
                  disabled={ragLoading !== null}
                />
              </div>
              <button
                className="primary-button"
                onClick={handleRagIndexConfluence}
                disabled={ragLoading !== null || !config.confluence.baseUrl || !config.ollama.endpoint || !ragSyncSpace.trim()}
                style={{ width: "100%", height: 42, display: "flex", alignItems: "center", justifyContent: "center", gap: 8 }}
                type="button"
              >
                {ragLoading === "confluence" ? (
                  <span className="material-symbols spin" style={{ fontSize: 18 }}>progress_activity</span>
                ) : (
                  <span className="material-symbols" style={{ fontSize: 18 }}>sync</span>
                )}
                {ragLoading === "confluence" ? "Mengindeks..." : "Sync Confluence"}
              </button>
            </div>

            <div className="surface-card" style={{ padding: 24 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
                <img src={jiraIcon} alt="Jira" style={{ width: 24, height: 24 }} />
                <h3 className="text-title" style={{ margin: 0 }}>Jira Project</h3>
              </div>
              <p className="text-body-sm" style={{ opacity: 0.7, marginBottom: 16 }}>
                Pilih project yang ingin diindeks. Summary, description, dan komentar akan di-embed.
              </p>
              <div style={{ marginBottom: 16 }}>
                <label className="text-body-sm" style={{ display: "block", marginBottom: 4, fontWeight: 500 }}>Target Project Key</label>
                <input
                  type="text"
                  className="text-input"
                  value={ragSyncProject}
                  onChange={(e) => setRagSyncProject(e.target.value)}
                  placeholder="e.g. PAY"
                  disabled={ragLoading !== null}
                />
              </div>
              <button
                className="primary-button"
                onClick={handleRagIndexJira}
                disabled={ragLoading !== null || !config.jira.baseUrl || !config.ollama.endpoint || !ragSyncProject.trim()}
                style={{ width: "100%", height: 42, display: "flex", alignItems: "center", justifyContent: "center", gap: 8 }}
                type="button"
              >
                {ragLoading === "jira" ? (
                  <span className="material-symbols spin" style={{ fontSize: 18 }}>progress_activity</span>
                ) : (
                  <span className="material-symbols" style={{ fontSize: 18 }}>sync</span>
                )}
                {ragLoading === "jira" ? "Mengindeks..." : "Sync Jira"}
              </button>
            </div>
          </div>

          {/* How it works + Clear */}
          <div style={{ display: "grid", gridTemplateColumns: "2fr 1fr", gap: 16 }}>
            <div className="surface-card" style={{ padding: 24 }}>
              <h3 className="text-title" style={{ marginBottom: 12, display: "flex", alignItems: "center", gap: 8 }}>
                <span className="material-symbols" style={{ fontSize: 20 }}>info</span>
                Cara Kerja RAG
              </h3>
              <div className="text-body-sm" style={{ lineHeight: 1.8, opacity: 0.8 }}>
                <p style={{ margin: "0 0 8px" }}><strong>1.</strong> Dokumen dari Confluence/Jira diambil dan dipecah menjadi potongan teks kecil (chunks).</p>
                <p style={{ margin: "0 0 8px" }}><strong>2.</strong> Setiap chunk diubah menjadi vector embedding menggunakan model embedding yang dipilih di Local AI Configuration via Ollama.</p>
                <p style={{ margin: "0 0 8px" }}><strong>3.</strong> Saat Anda bertanya di Chat Assistant, pertanyaan dicocokkan dengan chunks yang paling relevan.</p>
                <p style={{ margin: 0 }}><strong>4.</strong> Chunks relevan dikirim bersama pertanyaan ke model AI untuk menghasilkan jawaban yang akurat.</p>
              </div>
            </div>

            <div className="surface-card" style={{ padding: 24 }}>
              <h3 className="text-title" style={{ marginBottom: 12, display: "flex", alignItems: "center", gap: 8 }}>
                <span className="material-symbols" style={{ fontSize: 20, color: "var(--error)" }}>delete_sweep</span>
                Hapus Index
              </h3>
              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <button
                  className="secondary-button"
                  onClick={() => handleRagClear("confluence")}
                  disabled={ragLoading !== null || !ragStats?.confluenceChunks}
                  style={{ width: "100%", height: 36, fontSize: 13 }}
                  type="button"
                >
                  Hapus Confluence Index
                </button>
                <button
                  className="secondary-button"
                  onClick={() => handleRagClear("jira")}
                  disabled={ragLoading !== null || !ragStats?.jiraChunks}
                  style={{ width: "100%", height: 36, fontSize: 13 }}
                  type="button"
                >
                  Hapus Jira Index
                </button>
                <button
                  className="secondary-button"
                  onClick={() => void handleRagClearBitbucket()}
                  disabled={ragLoading !== null || !ragStats?.bitbucketChunks}
                  style={{ width: "100%", height: 36, fontSize: 13 }}
                  type="button"
                >
                  Hapus Bitbucket Cache
                </button>
                <button
                  className="secondary-button"
                  onClick={() => handleRagClear()}
                  disabled={ragLoading !== null || !ragStats?.totalChunks}
                  style={{ width: "100%", height: 36, fontSize: 13, color: "var(--error)" }}
                  type="button"
                >
                  Hapus Semua
                </button>
              </div>
            </div>
          </div>

          {/* Prerequisite info */}
          <div className="surface-card" style={{ padding: 20, marginTop: 24, display: "flex", gap: 12, alignItems: "flex-start" }}>
            <span className="material-symbols" style={{ fontSize: 20, color: "var(--primary)", flexShrink: 0 }}>lightbulb</span>
            <div className="text-body-sm" style={{ opacity: 0.7, lineHeight: 1.6 }}>
              <strong>Prerequisite:</strong> Pilih model embedding yang sudah terpasang di Ollama pada Local AI Configuration.
              Setelah Knowledge Base terisi, Chat Assistant akan otomatis menggunakan konteks dari knowledge base untuk menjawab pertanyaan Anda.
            </div>
          </div>
        </div>
      )}

      {settingsTab === "updates" && (
        <div className="updates-stack" style={{ display: "flex", flexDirection: "column", gap: 24 }}>
          <div className="card" style={{ padding: 24 }}>
            <div style={{ display: "flex", alignItems: "flex-start", gap: 16 }}>
              <div 
                style={{ 
                  width: 48, 
                  height: 48, 
                  borderRadius: 12, 
                  background: updateInfo?.updateAvailable ? "color-mix(in srgb, var(--warning) 12%, transparent)" : "color-mix(in srgb, var(--success) 12%, transparent)", 
                  display: "flex", 
                  alignItems: "center", 
                  justifyContent: "center",
                  color: updateInfo?.updateAvailable ? "var(--warning)" : "var(--success)"
                }}
              >
                <span className="material-symbols" style={{ fontSize: 28 }}>
                  {updateInfo?.updateAvailable ? "system_update" : "check_circle"}
                </span>
              </div>
              <div style={{ flex: 1 }}>
                <h3 style={{ fontSize: 18, fontWeight: 600, margin: 0 }}>
                  {updateInfo?.updateAvailable ? "Update Aplikasi Tersedia!" : "Aplikasi Sudah Up-to-Date"}
                </h3>
                <p style={{ fontSize: 14, color: "var(--on-surface-variant)", margin: "4px 0 0" }}>
                  {updateInfo?.updateAvailable 
                    ? `Versi baru v${updateInfo.latestVersion} tersedia untuk diunduh.` 
                    : `Anda menggunakan versi terbaru QA Buddy (v${updateInfo?.currentVersion || "0.1.0"}).`
                  }
                </p>
              </div>
            </div>

            <div 
              style={{ 
                marginTop: 24, 
                padding: 16, 
                background: "var(--surface-container-low)", 
                borderRadius: 8, 
                border: "1px solid var(--outline-variant)",
                display: "grid",
                gridTemplateColumns: "1fr 1fr",
                gap: 16,
                fontSize: 13
              }}
            >
              <div>
                <span style={{ color: "var(--on-surface-variant)" }}>Versi Saat Ini:</span>
                <div style={{ fontWeight: 600, marginTop: 2, fontSize: 14 }}>v{updateInfo?.currentVersion || "0.1.0"}</div>
              </div>
              <div>
                <span style={{ color: "var(--on-surface-variant)" }}>Versi Terbaru:</span>
                <div style={{ fontWeight: 600, marginTop: 2, fontSize: 14 }}>v{updateInfo?.latestVersion || "0.1.0"}</div>
              </div>
              <div style={{ gridColumn: "span 2", borderTop: "1px solid var(--outline-variant)", paddingTop: 12 }}>
                <span style={{ color: "var(--on-surface-variant)" }}>Pengecekan Terakhir:</span>
                <div style={{ fontWeight: 500, marginTop: 2 }}>
                  {updateInfo?.checkedAt 
                    ? new Date(updateInfo.checkedAt).toLocaleString("id-ID") 
                    : "Belum pernah diperiksa"
                  }
                </div>
              </div>
            </div>

            {downloadingUpdate && showDetailedProgress && (
              <div 
                style={{ 
                  marginTop: 24, 
                  padding: 16, 
                  background: "var(--surface-container-low)", 
                  borderRadius: 8, 
                  border: "1px solid var(--outline-variant)" 
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 12 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <span className="material-symbols rotating" style={{ color: "var(--tertiary)", fontSize: 20 }}>sync</span>
                    <span style={{ fontWeight: 600, fontSize: 14 }}>Mengunduh Update...</span>
                  </div>
                  <button
                    className="secondary-button"
                    onClick={() => setShowDetailedProgress(false)}
                    style={{ padding: "4px 12px", fontSize: 12, height: "auto" }}
                    type="button"
                  >
                    Sembunyikan
                  </button>
                </div>
                <div style={{ width: "100%", height: 8, background: "var(--surface-container-high)", borderRadius: 4, overflow: "hidden", marginBottom: 8 }}>
                  <div style={{ width: `${downloadProgress || 0}%`, height: "100%", background: "var(--tertiary)", transition: "width 0.1s ease" }} />
                </div>
                <div style={{ display: "flex", justifyContent: "space-between", fontSize: 12, color: "var(--on-surface-variant)" }}>
                  <span>{downloadProgress !== null ? `${Math.round(downloadProgress)}%` : "0%"}</span>
                  <span>Menyiapkan instalasi...</span>
                </div>
              </div>
            )}

            {downloadingUpdate && !showDetailedProgress && (
              <div 
                style={{ 
                  marginTop: 24, 
                  padding: 12, 
                  background: "var(--tertiary-container)", 
                  borderRadius: 8, 
                  border: "1px dashed var(--tertiary)", 
                  display: "flex", 
                  justifyContent: "space-between", 
                  alignItems: "center", 
                  fontSize: 13 
                }}
              >
                <span style={{ color: "var(--on-surface-variant)" }}>Unduhan sedang berjalan di background...</span>
                <button
                  className="link-button"
                  onClick={() => setShowDetailedProgress(true)}
                  style={{ color: "var(--tertiary)", fontWeight: 600 }}
                  type="button"
                >
                  [Tampilkan Detail]
                </button>
              </div>
            )}

            <div style={{ marginTop: 24, display: "flex", gap: 12 }}>
              {!downloadingUpdate && updateInfo?.updateAvailable && (
                <>
                  <button
                    className="primary-button"
                    onClick={() => void handleDownloadAndInstall()}
                    type="button"
                    style={{ display: "flex", alignItems: "center", gap: 8, padding: "10px 20px" }}
                  >
                    <span className="material-symbols" style={{ fontSize: 18 }}>download</span>
                    Unduh & Pasang Update
                  </button>
                  <button
                    className="secondary-button"
                    onClick={() => {
                      if (updateInfo.url) {
                        window.qaBuddy.openExternal(updateInfo.url).catch(() => {});
                      }
                    }}
                    type="button"
                    style={{ display: "flex", alignItems: "center", gap: 8, padding: "10px 20px" }}
                  >
                    <span className="material-symbols" style={{ fontSize: 18 }}>open_in_new</span>
                    GitHub Releases
                  </button>
                </>
              )}
              {!downloadingUpdate && (
                <button
                  className="secondary-button"
                  onClick={() => void handleCheckForUpdates()}
                  disabled={updateChecking}
                  type="button"
                  style={{ display: "flex", alignItems: "center", gap: 8, padding: "10px 20px" }}
                >
                  {updateChecking ? (
                    <span className="material-symbols rotating" style={{ fontSize: 18 }}>sync</span>
                  ) : (
                    <span className="material-symbols" style={{ fontSize: 18 }}>refresh</span>
                  )}
                  {updateChecking ? "Memeriksa..." : "Periksa Update"}
                </button>
              )}
            </div>
          </div>

          {updateInfo?.releaseNotes && (
            <div className="card" style={{ padding: 24 }}>
              <h4 style={{ fontSize: 15, fontWeight: 600, margin: "0 0 16px" }}>Catatan Rilis (Release Notes)</h4>
              <div 
                className="release-notes-content"
                style={{ 
                  fontSize: 14, 
                  lineHeight: 1.6, 
                  color: "var(--on-surface-variant)",
                  maxHeight: 400,
                  overflowY: "auto",
                  paddingRight: 8
                }}
                dangerouslySetInnerHTML={{ __html: formatReleaseNotes(updateInfo.releaseNotes) }}
              />
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function formatReleaseNotes(markdown: string): string {
  if (!markdown) return "Tidak ada catatan rilis.";
  
  let html = markdown
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#039;")
    .replace(/^### (.*$)/gim, '<h4 style="margin: 16px 0 8px; font-weight: 600; font-size: 15px; color: var(--primary);">$1</h4>')
    .replace(/^## (.*$)/gim, '<h3 style="margin: 20px 0 10px; font-weight: 600; font-size: 16px; border-bottom: 1px solid var(--outline-variant); padding-bottom: 4px;">$1</h3>')
    .replace(/^# (.*$)/gim, '<h2 style="margin: 24px 0 12px; font-weight: 700; font-size: 18px;">$1</h2>')
    .replace(/\*\*(.*?)\*\*/g, '<strong>$1</strong>')
    .replace(/\*(.*?)\*/g, '<em>$1</em>')
    .replace(/`(.*?)`/g, '<code style="background: var(--surface-container-high); padding: 2px 6px; borderRadius: 4px; font-family: monospace; font-size: 13px;">$1</code>')
    .replace(/^\s*[-*]\s+(.*$)/gim, '<li style="margin-left: 16px; margin-bottom: 6px; list-style-type: disc;">$1</li>')
    .replace(/\[(.*?)\]\((.*?)\)/g, '<a href="#" onClick="window.qaBuddy.openExternal(\'$2\'); return false;" style="color: var(--primary); text-decoration: underline;">$1</a>')
    .replace(/\n/g, '<br />');

  return html;
}
