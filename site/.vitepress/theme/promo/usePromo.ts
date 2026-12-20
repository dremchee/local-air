import { useData, withBase } from 'vitepress'
import type { Release } from '../../repository'
import { computed } from 'vue'
import { useCopy, useLanguage } from '../locales'
import en from '../locales/en/promo'
import ruCopy from '../locales/ru/promo'

export function usePromo() {
  const { page, theme } = useData<{ release?: Release | null }>()
  const news = computed(() => theme.value.release)
  const language = useLanguage()
  const ru = computed(() => language.value === 'ru')
  const text = useCopy(en, ruCopy, language)
  const href = (path = '', russian = ru.value) => withBase((russian ? '/ru/' : '/') + path)
  const alternate = (russian: boolean) => href(page.value.relativePath.replace(/^ru\//, '').replace(/\.md$/, '').replace(/^index$/, ''), russian)
  return { ru, news, text, href, alternate }
}
