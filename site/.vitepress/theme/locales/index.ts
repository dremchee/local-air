import { computed } from 'vue'
import { useData } from 'vitepress'

export function useLanguage() {
  const { localeIndex } = useData()
  return computed(() => localeIndex.value === 'ru' ? 'ru' : 'en')
}

export function useCopy<T>(en: T, ru: NoInfer<T>, language = useLanguage()) {
  return computed(() => language.value === 'ru' ? ru : en)
}
