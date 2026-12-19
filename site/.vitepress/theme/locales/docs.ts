import { useCopy } from './index'
import en from './en/docs'
import ru from './ru/docs'

export function useDocsCopy() {
  return useCopy(en, ru)
}
