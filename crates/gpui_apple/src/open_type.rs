use core_foundation::{
    array::{
        CFArray, CFArrayAppendValue, CFArrayCreateMutable, CFMutableArrayRef, kCFTypeArrayCallBacks,
    },
    base::{CFRelease, CFType, TCFType, kCFAllocatorDefault},
    dictionary::{
        CFDictionary, CFDictionaryCreate, CFDictionaryRef, kCFTypeDictionaryKeyCallBacks,
        kCFTypeDictionaryValueCallBacks,
    },
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use core_foundation_sys::locale::CFLocaleCopyPreferredLanguages;
use core_text::font_descriptor::{
    TraitAccessors, kCTFontFamilyNameAttribute, kCTFontItalicTrait, kCTFontSlantTrait,
    kCTFontTraitsAttribute, kCTFontWeightTrait,
};
use core_text::{
    font::{CTFont, CTFontRef, cascade_list_for_languages},
    font_descriptor::{
        CTFontDescriptor, CTFontDescriptorCreateWithAttributes, kCTFontCascadeListAttribute,
        kCTFontFeatureSettingsAttribute, kCTFontVariationAttribute,
    },
};
use font_kit::font::Font as FontKitFont;
use gpui::{FontFallbacks, FontFeatures, FontWeight};
use objc2_core_text::{kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue};

pub fn apply_features_and_fallbacks(
    font: &mut FontKitFont,
    features: &FontFeatures,
    fallbacks: Option<&FontFallbacks>,
) -> anyhow::Result<()> {
    unsafe {
        let mut keys = vec![kCTFontFeatureSettingsAttribute];
        let mut values = vec![generate_feature_array(features)];
        if let Some(fallbacks) = fallbacks
            && !fallbacks.fallback_list().is_empty()
        {
            keys.push(kCTFontCascadeListAttribute);
            values.push(generate_fallback_array(fallbacks, font));
        }
        let attrs = CFDictionaryCreate(
            kCFAllocatorDefault,
            keys.as_ptr() as _,
            values.as_ptr() as _,
            keys.len() as isize,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );

        for value in &values {
            CFRelease(*value as _);
        }

        let new_descriptor = CTFontDescriptorCreateWithAttributes(attrs);
        CFRelease(attrs as _);
        let new_descriptor = CTFontDescriptor::wrap_under_create_rule(new_descriptor);
        *font = copy_with_attributes(font, &new_descriptor);

        Ok(())
    }
}

/// The `wght` variation axis, by its OpenType tag.
const WEIGHT_AXIS: i64 = u32::from_be_bytes(*b"wght") as i64;

/// The range and current coordinate of a variable face's weight axis.
#[derive(Clone, Copy)]
pub(crate) struct WeightAxis {
    min: f64,
    max: f64,
    pub(crate) current: f64,
}

impl WeightAxis {
    pub(crate) fn of(native_font: &CTFont) -> Option<Self> {
        unsafe extern "C" {
            static kCTFontVariationAxisIdentifierKey: CFStringRef;
            static kCTFontVariationAxisMinimumValueKey: CFStringRef;
            static kCTFontVariationAxisMaximumValueKey: CFStringRef;
            static kCTFontVariationAxisDefaultValueKey: CFStringRef;
            fn CTFontCopyVariation(font: CTFontRef) -> CFDictionaryRef;
        }
        let axis_value = |axis: &CFDictionary<CFString, CFType>, key: CFStringRef| {
            axis.find(key)?.downcast::<CFNumber>()?.to_f64()
        };
        // SAFETY: the keys are immutable string constants Core Text exports.
        let (identifier_key, minimum_key, maximum_key, default_key) = unsafe {
            (
                kCTFontVariationAxisIdentifierKey,
                kCTFontVariationAxisMinimumValueKey,
                kCTFontVariationAxisMaximumValueKey,
                kCTFontVariationAxisDefaultValueKey,
            )
        };
        let axes = native_font.get_variation_axes()?;
        let weight_axis = axes
            .iter()
            .find(|axis| axis_value(axis, identifier_key) == Some(WEIGHT_AXIS as f64))?;
        let min = axis_value(&weight_axis, minimum_key)?;
        let max = axis_value(&weight_axis, maximum_key)?;
        let default = axis_value(&weight_axis, default_key)?;
        // Core Text can expose inverted bounds from a malformed fvar table.
        if !min.is_finite() || !max.is_finite() || min > max {
            return None;
        }

        let weight_axis = CFNumber::from(WEIGHT_AXIS);
        // SAFETY: `native_font` is a valid font. The function follows the Create Rule, so a non-null
        // result is owned here and wrapped exactly once. It holds only non-default axis values.
        let current = unsafe {
            let variation = CTFontCopyVariation(native_font.as_concrete_TypeRef());
            (!variation.is_null())
                .then(|| CFDictionary::<CFNumber, CFNumber>::wrap_under_create_rule(variation))
                .and_then(|variation| variation.find(&weight_axis)?.to_f64())
                .unwrap_or(default)
        };
        Some(Self { min, max, current })
    }

    /// Return the new axis position only if the requested weight changes the face.
    pub(crate) fn at_weight(self, weight: FontWeight) -> Option<Self> {
        let current = f64::from(weight.0).clamp(self.min, self.max);
        (weight.0.is_finite() && current != self.current).then_some(Self { current, ..self })
    }

    pub(crate) fn apply(self, font: &FontKitFont) -> FontKitFont {
        let weight_axis = CFNumber::from(WEIGHT_AXIS);
        let variation =
            CFDictionary::from_CFType_pairs(&[(weight_axis, CFNumber::from(self.current))]);
        // SAFETY: `kCTFontVariationAttribute` is an immutable string constant Core Text exports.
        let variation_key = unsafe { CFString::wrap_under_get_rule(kCTFontVariationAttribute) };
        let descriptor = core_text::font_descriptor::new_from_attributes(
            &CFDictionary::from_CFType_pairs(&[(variation_key, variation.as_CFType())]),
        );
        copy_with_attributes(font, &descriptor)
    }
}

/// A copy of `font` with the attributes of `descriptor` added to its own.
fn copy_with_attributes(font: &FontKitFont, descriptor: &CTFontDescriptor) -> FontKitFont {
    // font-kit uses the older core-text wrappers. Borrow the same CF objects for the generated
    // API, then transfer its create-rule ownership back.
    // SAFETY: both are valid Core Text objects of the types they're cast to.
    unsafe {
        let native_font = font.native_font();
        let generated_font = &*native_font
            .as_concrete_TypeRef()
            .cast::<objc2_core_text::CTFont>();
        let descriptor = &*descriptor
            .as_concrete_TypeRef()
            .cast::<objc2_core_text::CTFontDescriptor>();
        let new_font = generated_font.copy_with_attributes(0.0, std::ptr::null(), Some(descriptor));
        let new_font = CTFont::wrap_under_create_rule(
            objc2_core_foundation::CFRetained::into_raw(new_font)
                .as_ptr()
                .cast(),
        );
        font_kit::font::Font::from_native_font(&new_font)
    }
}

fn generate_feature_array(features: &FontFeatures) -> CFMutableArrayRef {
    unsafe {
        let feature_array = CFArrayCreateMutable(kCFAllocatorDefault, 0, &kCFTypeArrayCallBacks);
        for (tag, value) in features.tag_value_list() {
            let keys = [
                kCTFontOpenTypeFeatureTag as *const _,
                kCTFontOpenTypeFeatureValue as *const _,
            ];
            let tag = CFString::new(tag);
            let value = CFNumber::from(*value as i32);
            let values = [tag.as_CFTypeRef(), value.as_CFTypeRef()];
            let dict = CFDictionaryCreate(
                kCFAllocatorDefault,
                &keys as *const _ as _,
                &values as *const _ as _,
                2,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            CFArrayAppendValue(feature_array, dict as _);
            CFRelease(dict as _);
        }
        feature_array
    }
}

fn generate_fallback_array(fallbacks: &FontFallbacks, font: &mut FontKitFont) -> CFMutableArrayRef {
    unsafe {
        let symbolic_traits = font.native_font().symbolic_traits();
        let all_traits = font.native_font().all_traits();

        let fallback_array = CFArrayCreateMutable(kCFAllocatorDefault, 0, &kCFTypeArrayCallBacks);
        for user_fallback in fallbacks.fallback_list() {
            let name = CFString::from(user_fallback.as_str());

            let traits_keys = [kCTFontWeightTrait, kCTFontSlantTrait];
            let weight_value = CFNumber::from(all_traits.normalized_weight());
            let slant_value = CFNumber::from(if (symbolic_traits & kCTFontItalicTrait) != 0 {
                1.0
            } else {
                0.0
            });
            let traits_values = [weight_value.as_CFTypeRef(), slant_value.as_CFTypeRef()];
            let traits = CFDictionaryCreate(
                kCFAllocatorDefault,
                &traits_keys as *const _ as _,
                &traits_values as *const _ as _,
                traits_keys.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            drop(weight_value);
            drop(slant_value);

            let attr_keys = [kCTFontFamilyNameAttribute, kCTFontTraitsAttribute];
            let attr_values = [name.as_CFTypeRef(), traits as _];
            let attrs = CFDictionaryCreate(
                kCFAllocatorDefault,
                &attr_keys as *const _ as _,
                &attr_values as *const _ as _,
                attr_keys.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            CFRelease(traits as _);

            let fallback_desc = CTFontDescriptorCreateWithAttributes(attrs);
            CFRelease(attrs as _);

            CFArrayAppendValue(fallback_array, fallback_desc as _);
            CFRelease(fallback_desc as _);
        }

        append_system_fallbacks(fallback_array, &font.native_font());
        fallback_array
    }
}

fn append_system_fallbacks(fallback_array: CFMutableArrayRef, font: &CTFont) {
    unsafe {
        let preferred_languages: CFArray<CFString> =
            CFArray::wrap_under_create_rule(CFLocaleCopyPreferredLanguages());

        let default_fallbacks = cascade_list_for_languages(font, &preferred_languages);

        for desc in default_fallbacks
            .iter()
            .filter(|desc| desc.font_path().is_some())
        {
            CFArrayAppendValue(fallback_array, desc.as_concrete_TypeRef() as _);
        }
    }
}
