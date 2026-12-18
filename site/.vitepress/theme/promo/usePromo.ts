import { useData, withBase } from 'vitepress'
import { computed } from 'vue'

export function usePromo() {
  const { localeIndex, page } = useData()
  const ru = computed(() => localeIndex.value === 'ru')
  const t = (en: string, translated: string) => ru.value ? translated : en
  const href = (path = '', russian = ru.value) => withBase((russian ? '/ru/' : '/') + path)
  const alternate = (russian: boolean) => href(page.value.relativePath.replace(/^ru\//, '').replace(/\.md$/, '').replace(/^index$/, ''), russian)
  return { ru, t, href, alternate }
}
