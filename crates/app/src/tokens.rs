//! Tokens mecânicos de interface com os valores GSH atuais.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    S2,
}

impl Space {
    pub const fn px(self) -> f32 {
        match self {
            Self::S2 => 8.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radius {
    Px0,
    Px2,
    Px3,
    Px3_5,
    Px4,
    Px5,
    Px6,
    Px7,
    Px8,
    Px9,
    Px10,
    Px11,
    Px12,
    Px14,
    Px16,
    Px18,
    Px21,
    Px24,
    Px26,
    Px28,
    Px30,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevation {
    E1,
    E2,
    E3,
    E4,
}

impl Elevation {
    pub const fn blur(self) -> f32 {
        match self {
            Self::E1 => 5.0,
            Self::E2 => 12.0,
            Self::E3 => 24.0,
            Self::E4 => 18.0,
        }
    }

    pub const fn offset_y(self) -> f32 {
        match self {
            Self::E1 => 0.0,
            Self::E2 => 4.0,
            Self::E3 => 10.0,
            Self::E4 => 0.0,
        }
    }

    pub fn shadow(self, color: iced::Color) -> iced::Shadow {
        shadow(
            color,
            iced::Vector::new(0.0, self.offset_y()),
            self.blur(),
        )
    }
}

pub fn shadow(color: iced::Color, offset: iced::Vector, blur_radius: f32) -> iced::Shadow {
    iced::Shadow {
        color,
        offset,
        blur_radius,
    }
}

pub fn border(color: iced::Color, width: f32, radius: f32) -> iced::Border {
    iced::Border {
        color,
        width,
        radius: radius.into(),
    }
}

impl Radius {
    pub const fn px(self) -> f32 {
        match self {
            Self::Px0 => 0.0,
            Self::Px2 => 2.0,
            Self::Px3 => 3.0,
            Self::Px3_5 => 3.5,
            Self::Px4 => 4.0,
            Self::Px5 => 5.0,
            Self::Px6 => 6.0,
            Self::Px7 => 7.0,
            Self::Px8 => 8.0,
            Self::Px9 => 9.0,
            Self::Px10 => 10.0,
            Self::Px11 => 11.0,
            Self::Px12 => 12.0,
            Self::Px14 => 14.0,
            Self::Px16 => 16.0,
            Self::Px18 => 18.0,
            Self::Px21 => 21.0,
            Self::Px24 => 24.0,
            Self::Px26 => 26.0,
            Self::Px28 => 28.0,
            Self::Px30 => 30.0,
            Self::Full => 9999.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeRole {
    Px9,
    Px10,
    Px10_5,
    Px11,
    Px11_25,
    Px11_5,
    Px12,
    Px12_5,
    Px13,
    Px13_5,
    Px14,
    Px14_5,
    Px15,
    Px16,
    Px17,
    Px18,
    Px20,
    Px22,
    Px23,
    Px27,
    Px28,
    Px36,
    Px38,
    Px112,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    P0,
    P12,
    P14,
    P20,
    P25,
    P33,
    P35,
    P40,
    P45,
    P48,
    P50,
    P70,
    P90,
}

impl Alpha {
    pub const fn value(self) -> f32 {
        match self {
            Self::P0 => 0.0,
            Self::P12 => 0.12,
            Self::P14 => 0.14,
            Self::P20 => 0.2,
            Self::P25 => 0.25,
            Self::P33 => 0.33,
            Self::P35 => 0.35,
            Self::P40 => 0.4,
            Self::P45 => 0.45,
            Self::P48 => 0.48,
            Self::P50 => 0.5,
            Self::P70 => 0.7,
            Self::P90 => 0.9,
        }
    }
}

impl TypeRole {
    pub const fn size(self) -> f32 {
        match self {
            Self::Px9 => 9.0,
            Self::Px10 => 10.0,
            Self::Px10_5 => 10.5,
            Self::Px11 => 11.0,
            Self::Px11_25 => 11.25,
            Self::Px11_5 => 11.5,
            Self::Px12 => 12.0,
            Self::Px12_5 => 12.5,
            Self::Px13 => 13.0,
            Self::Px13_5 => 13.5,
            Self::Px14 => 14.0,
            Self::Px14_5 => 14.5,
            Self::Px15 => 15.0,
            Self::Px16 => 16.0,
            Self::Px17 => 17.0,
            Self::Px18 => 18.0,
            Self::Px20 => 20.0,
            Self::Px22 => 22.0,
            Self::Px23 => 23.0,
            Self::Px27 => 27.0,
            Self::Px28 => 28.0,
            Self::Px36 => 36.0,
            Self::Px38 => 38.0,
            Self::Px112 => 112.0,
        }
    }
}
