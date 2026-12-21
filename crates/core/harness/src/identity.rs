use crate::Error;
use serde::{Deserialize, Serialize};

macro_rules! identifier {
    ($name:ident, $kind:literal) => {
        #[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, Error> {
                let value = value.into();
                if value.is_empty()
                    || !value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                {
                    return Err(Error::InvalidIdentifier($kind));
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = Error;
            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

identifier!(OrganizationId, "organization ID");
identifier!(PrincipalId, "principal ID");
identifier!(ProjectId, "project ID");
identifier!(SpaceId, "space ID");
identifier!(AccountId, "account ID");
identifier!(TaskId, "task ID");
identifier!(SessionId, "session ID");
identifier!(RequestId, "request ID");
identifier!(Revision, "context revision");
identifier!(MemoryId, "memory ID");
identifier!(ProcedureId, "procedure ID");
identifier!(CapabilityId, "capability ID");
identifier!(ActionId, "action ID");
identifier!(ArtifactId, "artifact ID");

impl SpaceId {
    /// The ID a space occupies in a scope's principal slot.
    pub fn principal(&self) -> PrincipalId {
        PrincipalId(self.0.clone())
    }
    /// The project ID that keys the space's own notes and work.
    pub fn project(&self) -> ProjectId {
        ProjectId(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_reject_paths_and_control_characters() {
        for input in ["", "a/b", "../b", "a\nb", "a b", "a\0b"] {
            assert!(PrincipalId::new(input).is_err(), "{input:?}");
        }
        assert!(PrincipalId::new("person-1").is_ok());
    }

    #[test]
    fn deserialization_cannot_bypass_validation() {
        assert!(serde_json::from_str::<AccountId>("\"a/b\"").is_err());
    }
}
