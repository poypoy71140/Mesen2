//! Sauvegarde instantanée : un même code sert à écrire et à relire l'état,
//! ce qui évite tout décalage entre les deux.

pub struct State {
    data: Vec<u8>,
    pos: usize,
    saving: bool,
    pub failed: bool,
}

impl State {
    pub fn saver() -> Self {
        State { data: Vec::with_capacity(32 * 1024), pos: 0, saving: true, failed: false }
    }
    pub fn loader(data: Vec<u8>) -> Self {
        State { data, pos: 0, saving: false, failed: false }
    }
    pub fn is_saving(&self) -> bool {
        self.saving
    }
    pub fn finish(self) -> Vec<u8> {
        self.data
    }
    pub fn at_end(&self) -> bool {
        self.pos == self.data.len()
    }
    pub fn bytes(&mut self, b: &mut [u8]) {
        if self.saving {
            self.data.extend_from_slice(b);
        } else if self.data.len() - self.pos >= b.len() {
            b.copy_from_slice(&self.data[self.pos..self.pos + b.len()]);
            self.pos += b.len();
        } else {
            self.failed = true;
        }
    }
}

pub trait Persist {
    fn persist(&mut self, s: &mut State);
}

macro_rules! persist_num {
    ($($t:ty),*) => {$(
        impl Persist for $t {
            #[inline]
            fn persist(&mut self, s: &mut State) {
                let mut b = self.to_le_bytes();
                s.bytes(&mut b);
                *self = <$t>::from_le_bytes(b);
            }
        }
    )*};
}
persist_num!(u8, u16, u32, u64, i8, i16, i32, i64, f32);

impl Persist for bool {
    fn persist(&mut self, s: &mut State) {
        let mut b = *self as u8;
        b.persist(s);
        *self = b != 0;
    }
}
impl Persist for usize {
    fn persist(&mut self, s: &mut State) {
        let mut b = *self as u64;
        b.persist(s);
        *self = b as usize;
    }
}
impl<T: Persist, const N: usize> Persist for [T; N] {
    fn persist(&mut self, s: &mut State) {
        for x in self.iter_mut() {
            x.persist(s);
        }
    }
}
/// Les vecteurs gardent leur taille : elle dépend du jeu, pas de l'instant.
impl<T: Persist> Persist for Vec<T> {
    fn persist(&mut self, s: &mut State) {
        for x in self.iter_mut() {
            x.persist(s);
        }
    }
}

#[macro_export]
macro_rules! persist {
    ($s:expr; $($f:expr),* $(,)?) => {{ $( $crate::state::Persist::persist(&mut $f, $s); )* }};
}

/// Déclare une structure dont tous les champs font partie de l'état sauvegardé.
#[macro_export]
macro_rules! stateful {
    ($(#[$m:meta])* $v:vis struct $name:ident { $($(#[$fm:meta])* $fv:vis $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])* $v struct $name { $($(#[$fm])* $fv $f: $t),* }
        impl $crate::state::Persist for $name {
            fn persist(&mut self, s: &mut $crate::state::State) {
                $( $crate::state::Persist::persist(&mut self.$f, s); )*
            }
        }
    };
}
