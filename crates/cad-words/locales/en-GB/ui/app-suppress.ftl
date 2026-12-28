### Text of crates/cad-ui/src/app_suppress.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in suppressed_refusal
ui-app-suppress-label-is-suppressed-with-with-unsuppress = { $label } is suppressed because { $with } is suppressed. Unsuppress { $with } first.
# in suppressed_refusal
ui-app-suppress-label-is-suppressed-unsuppress-it-first = { $label } is suppressed. Unsuppress it first.
# in suppress, passed to Err
ui-app-suppress-open-a-part-first = Open a part first
# in suppress, passed to ok_or
ui-app-suppress-this-document-has-no-part = This document does not contain a part
# in suppress, passed to on
ui-app-suppress-select-the-features-to-suppress = Select the features to suppress
# in suppress, passed to else
ui-app-suppress-select-the-suppressed-features-to-put = Select the suppressed features to unsuppress
# in suppress, passed to Err
ui-app-suppress-label-of-is-not-a-feature = { $label_of } cannot be suppressed, because it is not a feature in the tree
# in suppress, passed to on
ui-app-suppress-suppressing = Suppressing
# in suppress, passed to else
ui-app-suppress-unsuppressing = Unsuppressing
# in suppress, passed to on
ui-app-suppress-suppress = Suppress
# in suppress, passed to else
ui-app-suppress-unsuppress = Unsuppress
# in suppressed_said, passed to labels
ui-app-suppress-a-and-b = { $a } and { $b }
# in suppressed_said, passed to labels
ui-app-suppress-count-features = { $count } features
# in suppressed_said, passed to with
ui-app-suppress-unsuppressed-named = Unsuppressed { $named }
# in suppressed_said, passed to with
ui-app-suppress-unsuppressed-named-and-w-with-it = Unsuppressed { $named } and { $w }
# in suppressed_said, passed to went
ui-app-suppress-suppressed-named = Suppressed { $named }
# in suppressed_said, passed to went
ui-app-suppress-suppressed-named-and-n-features-that = { $n ->
    [one] Suppressed { $named }, and { $n } feature that uses it
   *[other] Suppressed { $named }, and { $n } features that use it
}
