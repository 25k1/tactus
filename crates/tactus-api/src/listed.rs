/// Declares a fieldless enum together with `ALL`, every variant in declaration order.
#[macro_export]
macro_rules! listed_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident),* $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $($(#[$variant_meta])* $variant),*
        }

        impl $name {
            $vis const ALL: [$name; [$(stringify!($variant)),*].len()] = [$($name::$variant),*];
        }
    };
}

#[cfg(test)]
mod tests {
    crate::listed_enum! {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Sample {
            First,
            Second,
            Third,
        }
    }

    #[test]
    fn lists_every_variant_in_order() {
        assert_eq!(Sample::ALL, [Sample::First, Sample::Second, Sample::Third]);
    }
}
