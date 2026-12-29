/* Settings, opened at one of its categories, or at one setting, from another screen. */
import type { NavigateFunction } from 'react-router'

/** Goes to a category (`agents`), or to one setting in it (`agents.monthlyLimit`), which is brought into view. */
export function showSettings(navigate: NavigateFunction, where: string) {
  const [category] = where.split('.')
  navigate(where.includes('.') ? `/settings/${category}/${where}` : `/settings/${where}`)
}
