//! Иконки без Win32: изображение, пиксельные преобразования и ограниченный LRU-кэш (раздел 7.1 ТЗ).

use std::collections::HashMap;
use std::hash::Hash;

/// RGBA-изображение (не премультиплицированное), строки сверху вниз.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// BGRA → RGBA на месте (формат DIB → формат текстур).
pub fn bgra_to_rgba(buf: &mut [u8]) {
    for px in buf.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

/// Старые иконки без альфа-канала: GDI отдаёт alpha = 0 во всех пикселях. Тогда прозрачность
/// берётся из маски (32-bpp BGRA; чёрный пиксель маски — непрозрачный, белый — прозрачный).
/// Возвращает `true`, если альфа была восстановлена из маски.
pub fn alpha_from_mask_if_missing(rgba: &mut [u8], mask_bgra: &[u8]) -> bool {
    if rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0) || mask_bgra.len() != rgba.len() {
        return false;
    }
    for (px, m) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(mask_bgra.as_chunks::<4>().0)
    {
        px[3] = if m[0] == 0 { 255 } else { 0 };
    }
    true
}

/// LRU-кэш с ограничением по числу записей.
#[derive(Debug)]
pub struct LruCache<K, V> {
    cap: usize,
    tick: u64,
    map: HashMap<K, (V, u64)>,
}

impl<K: Hash + Eq + Clone, V> LruCache<K, V> {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            tick: 0,
            map: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn contains(&self, k: &K) -> bool {
        self.map.contains_key(k)
    }

    /// Чтение обновляет «свежесть» записи.
    pub fn get(&mut self, k: &K) -> Option<&V> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(k).map(|e| {
            e.1 = t;
            &e.0
        })
    }

    /// Вставка; при переполнении вытесняется самая давно использованная запись.
    pub fn insert(&mut self, k: K, v: V) {
        self.tick += 1;
        if !self.map.contains_key(&k) && self.map.len() >= self.cap {
            if let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, e)| e.1)
                .map(|(k, _)| k.clone())
            {
                self.map.remove(&oldest);
            }
        }
        self.map.insert(k, (v, self.tick));
    }

    /// Инвалидация: оставить только записи, для которых `keep` истинно.
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.map.retain(|k, _| keep(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_swap() {
        let mut p = [1, 2, 3, 4, 5, 6, 7, 8];
        bgra_to_rgba(&mut p);
        assert_eq!(p, [3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn mask_used_only_when_alpha_missing() {
        let mask = [0, 0, 0, 0, 255, 255, 255, 0]; // opaque, transparent
        let mut no_alpha = [9, 9, 9, 0, 9, 9, 9, 0];
        assert!(alpha_from_mask_if_missing(&mut no_alpha, &mask));
        assert_eq!([no_alpha[3], no_alpha[7]], [255, 0]);
        let mut has_alpha = [9, 9, 9, 128, 9, 9, 9, 0];
        assert!(!alpha_from_mask_if_missing(&mut has_alpha, &mask));
        assert_eq!(has_alpha[3], 128);
        let mut bad_len = [0u8; 4];
        assert!(!alpha_from_mask_if_missing(&mut bad_len, &mask));
    }

    #[test]
    fn lru_evicts_least_recently_used() {
        let mut c = LruCache::new(2);
        c.insert(1, "a");
        c.insert(2, "b");
        assert_eq!(c.get(&1), Some(&"a")); // 2 теперь самая старая
        c.insert(3, "c");
        assert!(c.contains(&1) && c.contains(&3) && !c.contains(&2));
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn lru_reinsert_does_not_evict_and_retain_invalidates() {
        let mut c = LruCache::new(2);
        c.insert(1, 10);
        c.insert(2, 20);
        c.insert(2, 21);
        assert_eq!(c.len(), 2);
        c.retain(|k| *k == 1);
        assert!(c.contains(&1) && !c.contains(&2));
        assert!(!c.is_empty());
    }
}
