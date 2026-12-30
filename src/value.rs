#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BasicType {
    Integer,

    #[default]
    Single,

    Double,
    Text,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
}

impl BasicType {
    pub fn suffix(self) -> char {
        match self {
            Self::Integer => '%',
            Self::Single => '!',
            Self::Double => '#',
            Self::Text => '$',
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.chars().last() {
            Some('%') => Some(Self::Integer),
            Some('!') => Some(Self::Single),
            Some('#') => Some(Self::Double),
            Some('$') => Some(Self::Text),

            _ => None,
        }
    }

    // VM에서 이미 자료형이 결정된 이름 처리
    pub fn stored(name: &str) -> Self {
        Self::from_name(name)
            .unwrap_or(Self::Double)
    }

    pub fn default_value(self) -> Value {
        match self {
            Self::Text => Value::Text(String::new()),

            _ => Value::Number(0.0),
        }
    }

    pub fn coerce(
        self,
        value: Value,
    ) -> Result<Value, String> {
        match (self, value) {
            (Self::Text, Value::Text(s)) => {
                Ok(Value::Text(s))
            }

            (Self::Text, _) => {
                Err("Type mismatch".into())
            }

            (kind, Value::Number(n)) => {
                if !n.is_finite() {
                    return Err("Overflow".into());
                }

                let result = match kind {
                    Self::Integer => {
                        let n = n.round();

                        if !(-32768.0..=32767.0)
                            .contains(&n)
                        {
                            return Err("Overflow".into());
                        }

                        n
                    }

                    Self::Single => {
                        (n as f32) as f64
                    }

                    Self::Double => n,

                    Self::Text => unreachable!(),
                };

                if !result.is_finite() {
                    return Err("Overflow".into());
                }

                Ok(Value::Number(result))
            }

            _ => Err("Type mismatch".into()),
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Text(s) => write!(f, "{s}"),
        }
    }
}
