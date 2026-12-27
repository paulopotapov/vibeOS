//! Centro de notificações: guarda os últimos avisos do sistema num buffer circular.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use crate::sync::Mutex;

pub const MAX_ENTRIES: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub timestamp: u64,
    pub text: String,
    pub action_path: Option<String>,
}

struct Ring {
    entries: VecDeque<Notice>,
}

impl Ring {
    const fn new() -> Self {
        Self { entries: VecDeque::new() }
    }

    fn push_entry(&mut self, timestamp: u64, text: String, action_path: Option<String>) {
        while self.entries.len() >= MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(Notice { timestamp, text, action_path });
    }

    fn push(&mut self, timestamp: u64, text: String) {
        self.push_entry(timestamp, text, None);
    }

    fn push_action(&mut self, timestamp: u64, text: String, path: String) {
        self.push_entry(timestamp, text, Some(path));
    }

    fn list(&self) -> Vec<Notice> {
        self.entries.iter().rev().cloned().collect()
    }

    fn count(&self) -> usize {
        self.entries.len()
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

static NOTIFICATIONS: Mutex<Ring> = Mutex::new(Ring::new());

/// Regista um aviso; se o buffer estiver cheio, descarta o mais antigo.
/// Não pode ser chamado a partir de uma IRQ.
pub fn push(timestamp: u64, text: String) {
    NOTIFICATIONS.lock().push(timestamp, text);
}

/// Regista um aviso associado a um ficheiro; se o buffer estiver cheio, descarta o mais antigo.
/// Não pode ser chamado a partir de uma IRQ.
pub fn push_action(timestamp: u64, text: String, path: String) {
    NOTIFICATIONS.lock().push_action(timestamp, text, path);
}

/// Devolve os avisos atuais, do mais recente para o mais antigo.
pub fn list() -> Vec<Notice> {
    NOTIFICATIONS.lock().list()
}

pub fn count() -> usize {
    NOTIFICATIONS.lock().count()
}

pub fn clear() {
    NOTIFICATIONS.lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn push_list_newest_first_and_count() {
        let mut ring = Ring::new();
        assert_eq!(ring.count(), 0);
        assert!(ring.list().is_empty());

        ring.push(10, String::from("primeiro"));
        ring.push(20, String::from("segundo"));
        ring.push_action(30, String::from("terceiro"), String::from("/capturas/a.png"));

        assert_eq!(ring.count(), 3);
        assert_eq!(
            ring.list(),
            Vec::from([
                Notice { timestamp: 30, text: String::from("terceiro"), action_path: Some(String::from("/capturas/a.png")) },
                Notice { timestamp: 20, text: String::from("segundo"), action_path: None },
                Notice { timestamp: 10, text: String::from("primeiro"), action_path: None },
            ])
        );
    }

    #[test]
    fn cap_evicts_oldest() {
        let mut ring = Ring::new();
        for i in 0..(MAX_ENTRIES + 5) {
            ring.push(i as u64, format!("aviso {i}"));
        }

        assert_eq!(ring.count(), MAX_ENTRIES);
        let items = ring.list();
        assert_eq!(items.len(), MAX_ENTRIES);
        assert_eq!(items.first(), Some(&Notice { timestamp: (MAX_ENTRIES + 4) as u64, text: format!("aviso {}", MAX_ENTRIES + 4), action_path: None }));
        assert_eq!(items.last(), Some(&Notice { timestamp: 5, text: String::from("aviso 5"), action_path: None }));
        for (offset, notice) in items.iter().enumerate() {
            let expected = (MAX_ENTRIES + 4 - offset) as u64;
            assert_eq!(notice.timestamp, expected);
            assert_eq!(notice.text, format!("aviso {expected}"));
            assert_eq!(notice.action_path, None);
        }
    }

    #[test]
    fn clear_empties_buffer() {
        let mut ring = Ring::new();
        ring.push(1, String::from("a"));
        ring.push(2, String::from("b"));
        assert_eq!(ring.count(), 2);

        ring.clear();
        assert_eq!(ring.count(), 0);
        assert!(ring.list().is_empty());

        ring.clear();
        assert_eq!(ring.count(), 0);

        ring.push(3, String::from("c"));
        assert_eq!(ring.count(), 1);
        assert_eq!(ring.list(), Vec::from([Notice { timestamp: 3, text: String::from("c"), action_path: None }]));
    }

    #[test]
    fn public_api_roundtrip() {
        clear();
        assert_eq!(count(), 0);
        assert!(list().is_empty());

        for i in 0..(MAX_ENTRIES + 2) {
            push(i as u64, format!("n{i}"));
        }
        assert_eq!(count(), MAX_ENTRIES);
        let items = list();
        assert_eq!(items.len(), MAX_ENTRIES);
        assert_eq!(items[0], Notice { timestamp: (MAX_ENTRIES + 1) as u64, text: format!("n{}", MAX_ENTRIES + 1), action_path: None });
        assert_eq!(items[MAX_ENTRIES - 1], Notice { timestamp: 2, text: String::from("n2"), action_path: None });

        push_action(999, String::from("foto"), String::from("/capturas/foto.png"));
        assert_eq!(list()[0], Notice { timestamp: 999, text: String::from("foto"), action_path: Some(String::from("/capturas/foto.png")) });

        clear();
        assert_eq!(count(), 0);
        assert!(list().is_empty());
    }
}
