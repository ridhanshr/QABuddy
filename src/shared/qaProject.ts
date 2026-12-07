/** Same rule as the backend (`services/qa_projects.rs::normalize_project`); the backend decides. */
export const PROJECT_MIN = 2;
export const PROJECT_MAX = 40;

export type ProjectCheck = { ok: true; project: string } | { ok: false; error: string };

export function checkProjectCode(raw: string): ProjectCheck {
  const project = raw.trim().toUpperCase();
  if (!project) return { ok: false, error: "Kode project wajib diisi." };
  if (project.length < PROJECT_MIN || project.length > PROJECT_MAX) {
    return { ok: false, error: `Kode project harus ${PROJECT_MIN} sampai ${PROJECT_MAX} karakter.` };
  }
  if (!/^[A-Z0-9_-]+$/.test(project)) return { ok: false, error: "Kode project hanya boleh huruf A-Z, angka 0-9, '-' dan '_'." };
  return { ok: true, project };
}

/** Prefilled title: project and document type. The user may edit it. */
export const suggestTitle = (project: string, documentType: string): string => `${project} - ${documentType.toUpperCase()}`;
