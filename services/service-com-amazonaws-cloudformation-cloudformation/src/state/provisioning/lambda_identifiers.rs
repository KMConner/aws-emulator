// SPDX-License-Identifier: CC0-1.0

//! The Lambda identifier rules this crate reads physical resource ids by.
//!
//! Copied from the Lambda service crate rather than taken from it: that crate pulls in
//! RustPython and `getrusage`, neither of which builds on Windows.

const ARN_NAMESPACE: &str = "lambda";
const FUNCTION_RESOURCE_TYPE_PREFIX: &str = "function:";
const NON_FUNCTION_RESOURCE_TYPES: &[&str] = &[
    "layer",
    "code-signing-config",
    "event-source-mapping",
    "capacity-provider",
    "runtime",
];

pub(super) const EXECUTION_ROLE_PRINCIPAL: &str = "lambda.amazonaws.com";
pub(super) const ROLE_NOT_ASSUMABLE_MESSAGE: &str =
    "The role defined for the function cannot be assumed by Lambda.";

pub(super) struct FunctionReference {
    pub(super) name: String,
    /// The version or alias the reference carried.
    pub(super) qualifier: Option<String>,
    /// Whether the reference was a full or partial ARN rather than a name.
    pub(super) was_arn: bool,
}

/// Split a function name or ARN into its name and qualifier, or `None` when it is neither.
pub(super) fn parse_function_reference(value: &str) -> Option<FunctionReference> {
    if value.starts_with("arn:") {
        let resource = ::service_common::arn::parse_of(value, ARN_NAMESPACE)?.resource;
        let resource_type = resource.split(':').next().unwrap_or(resource);
        if NON_FUNCTION_RESOURCE_TYPES.contains(&resource_type) {
            return None;
        }
        return name_and_qualifier(without_function_prefix(resource), true);
    }

    // A name may itself be twelve digits, so only the `function:` that follows makes the
    // leading segment an account id.
    if let Some((account, resource)) = value.split_once(':') {
        let is_account_id =
            account.len() == 12 && account.bytes().all(|byte| byte.is_ascii_digit());
        if is_account_id && resource.starts_with(FUNCTION_RESOURCE_TYPE_PREFIX) {
            return name_and_qualifier(without_function_prefix(resource), true);
        }
    }

    name_and_qualifier(without_function_prefix(value), false)
}

fn without_function_prefix(value: &str) -> &str {
    value
        .strip_prefix(FUNCTION_RESOURCE_TYPE_PREFIX)
        .unwrap_or(value)
}

fn name_and_qualifier(value: &str, was_arn: bool) -> Option<FunctionReference> {
    let (name, qualifier) = match value.split_once(':') {
        None => (value, None),
        Some((name, qualifier)) if !qualifier.is_empty() && !qualifier.contains(':') => {
            (name, Some(qualifier))
        }
        Some(_) => return None,
    };
    (!name.is_empty()).then(|| FunctionReference {
        name: name.to_string(),
        qualifier: qualifier.map(str::to_string),
        was_arn,
    })
}

/// The layer name and version a published layer version's ARN names, or `None` for any
/// other value, the `awslayer` ARNs of layers Lambda itself provides included.
pub(super) fn parse_published_layer_version_arn(value: &str) -> Option<(String, i64)> {
    let resource = ::service_common::arn::parse_of(value, ARN_NAMESPACE)?.resource;
    let (name, version) = resource.strip_prefix("layer:")?.split_once(':')?;
    let is_layer_name = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    let version = version.parse::<i64>().ok().filter(|version| *version > 0)?;
    is_layer_name.then(|| (name.to_string(), version))
}
