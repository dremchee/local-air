import { computed, watch, type Ref } from 'vue';

import { changed, copy } from './api';

export const groups = {
  'sensors/home': 'HomeSensors',
  'sensors/pm25': 'Pm25Sensor',
  'sensors/offsets': 'Offsets',
  'sensors/calibration': 'ResetSensors',
  'display/sleep': 'AutoScreenOff',
  'display/navigation': 'Navigation',
  'display/units': 'Units',
  'system/update': 'SystemUpdate',
  'system/about': 'About',
  'system/diagnostics': 'Diagnostics',
  'system/diagnostics/processes': 'Processes',
};

// Each page edits part of a shared device profile. Keep sibling drafts out
// of submissions and only reset fields that the device actually updated.
export function useGroupDraft<T extends object>(
  page: Ref<string>,
  draft: Ref<T>,
  snapshot: () => T,
  fields: Record<string, (keyof T)[]>,
) {
  const saved = computed(snapshot);
  const keys = (name: string) => fields[name] ?? [];
  const dirty = (name: string) => keys(name).some((k) => changed(draft.value[k], saved.value[k]));
  const pending = computed(() => {
    const next = copy(saved.value);
    for (const k of keys(page.value)) next[k] = draft.value[k];
    return next;
  });
  function undo() {
    for (const k of keys(page.value)) draft.value[k] = copy(saved.value[k]);
  }
  watch(saved, (next, previous) => {
    for (const k of Object.keys(next) as (keyof T)[]) {
      if (changed(next[k], previous[k])) draft.value[k] = copy(next[k]);
    }
  });
  return { dirty, pending, undo };
}
