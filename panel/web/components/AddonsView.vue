<script setup lang="ts">
import { onActivated, onMounted, shallowRef, useTemplateRef } from 'vue';

import { installPackage, readPackage, readPackageFile, request } from '../api';
import { useStation } from '../station';
import type { AddonProblem, Addons } from '../types';

const { words, busy, operation, perform, toast, failure } = useStation();
const addons = shallowRef<Addons | null>(null);
const archive = useTemplateRef<HTMLInputElement>('archive');
const folder = useTemplateRef<HTMLInputElement>('folder');
const files = shallowRef<Record<string, string> | null>(null);
const problems = shallowRef<AddonProblem[]>([]);
const removing = shallowRef('');

async function refresh() {
  try {
    addons.value = await request('addons', {});
  } catch (error) {
    failure(error);
  }
}
onMounted(refresh);
onActivated(refresh);

function clear() {
  files.value = null;
  for (const input of [archive.value, folder.value]) if (input) input.value = '';
}
async function choose(event: Event) {
  const input = event.target as HTMLInputElement;
  const other = input === archive.value ? folder.value : archive.value;
  if (other) other.value = '';
  problems.value = [];
  const chosen = input.files;
  if (!chosen?.length) files.value = null;
  else files.value = input === archive.value ? await readPackageFile(chosen[0]!) : await readPackage(chosen);
  if (chosen?.length && !files.value) {
    input.value = '';
    toast.error('WebCheckFields');
  }
}
function install() {
  const selected = files.value;
  if (!selected) return;
  return perform('addon-install', async () => {
    const result = await installPackage(selected);
    if (result.ok) {
      problems.value = [];
      clear();
      toast.success('WebAddonsInstalled');
    } else {
      problems.value = result.errors;
      toast.error('WebAddonsRejected');
    }
    await refresh();
  });
}
function remove(name: string) {
  if (removing.value !== name) {
    removing.value = name;
    return;
  }
  return perform('addon-remove', async () => {
    await request('addons/remove', { name });
    removing.value = '';
    toast.success('WebAddonsRemoved');
    await refresh();
  });
}
const where = (p: AddonProblem) => [p.file, p.path].filter(Boolean).join(' ');
</script>

<template>
  <section id="addons">
    <p>{{ words.WebAddonsHint }}</p>
    <fieldset>
      <p v-if="addons && !addons.installed.length && !addons.failed.length">{{ words.WebAddonsEmpty }}</p>
      <div v-for="addon in addons?.installed ?? []" :key="addon.name" class="addon">
        <div>
          <strong>{{ addon.title }}</strong>
          <span>{{ addon.id }} · {{ addon.version }}</span>
        </div>
        <button
          type="button"
          class="subtle"
          :disabled="busy"
          :aria-busy="operation === 'addon-remove' && removing === addon.name"
          @click="remove(addon.name)"
        >
          {{ removing === addon.name ? words.WebAddonsRemoveConfirm : words.WebAddonsRemove }}
        </button>
      </div>
      <div v-for="addon in addons?.failed ?? []" :key="addon.name" class="addon failed">
        <div>
          <strong>{{ addon.name }}</strong>
          <span>{{ words.AddonFailed }}</span>
          <ul>
            <li v-for="(p, i) in addon.errors" :key="i">
              <code>{{ where(p) }}</code>
              {{ p.message }}
            </li>
          </ul>
        </div>
        <button type="button" class="subtle" :disabled="busy" @click="remove(addon.name)">
          {{ removing === addon.name ? words.WebAddonsRemoveConfirm : words.WebAddonsRemove }}
        </button>
      </div>
    </fieldset>
    <div class="install">
      <label for="addon-file">{{ words.WebAddonsFile }}</label>
      <input ref="archive" id="addon-file" type="file" accept=".lair" :disabled="busy" @change="choose" />
      <label for="addon-folder">{{ words.WebAddonsFolder }}</label>
      <input
        ref="folder"
        id="addon-folder"
        type="file"
        webkitdirectory
        multiple
        :disabled="busy"
        @change="choose"
      />
      <button
        type="button"
        class="primary"
        :disabled="busy || !files"
        :aria-busy="operation === 'addon-install'"
        @click="install"
      >
        {{ words.WebAddonsInstall }}
      </button>
      <ul v-if="problems.length" class="error" role="alert">
        <li v-for="(p, i) in problems" :key="i">
          <code>{{ where(p) }}</code>
          {{ p.message }}
        </li>
      </ul>
    </div>
  </section>
</template>

<style scoped>
.addon {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 0;
}
.addon + .addon {
  border-top: 1px solid var(--border);
}
.addon div {
  display: grid;
  gap: 4px;
}
.addon span {
  color: var(--soft);
}
.addon ul,
.install ul {
  margin: 4px 0 0;
  padding-inline-start: 18px;
}
.install {
  display: grid;
  justify-items: start;
  gap: 12px;
  margin-top: 16px;
}
.install input {
  width: 100%;
  height: auto;
  padding: 8px;
}
code {
  font-size: 0.9em;
}
</style>
