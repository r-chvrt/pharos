import type { PartialDictionary } from "../i18n";

// Spanish comes after French and English: missing keys fall back to English.
export const es: PartialDictionary = {
  language: {
    label: "Idioma",
    system: "Idioma del sistema",
    hint: "Se aplica a todas las ventanas y al menú del área de notificación.",
    saveFailed: "No se pudo guardar el idioma: {error}",
  },
};
