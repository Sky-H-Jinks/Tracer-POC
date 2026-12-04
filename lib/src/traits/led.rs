use embedded_hal::digital::{OutputPin, PinState};

pub enum Polarity {
    ActiveHigh,
    ActiveLow,
}

pub enum Colour {
    Red,
    Blue,
    Green,
}

pub struct LedLights<P> {
    red: P,
    green: P,
    blue: P,
    polarity: Polarity,
}

pub trait Led {
    fn on(&mut self, colour: Colour);
    fn off(&mut self, colour: Colour);
}

impl<P: OutputPin> LedLights<P> {
    pub fn new(red: P, green: P, blue: P, polarity: Polarity) -> Self {
        Self {
            red,
            green,
            blue,
            polarity,
        }
    }

    fn on_state(&self) -> PinState {
        match self.polarity {
            Polarity::ActiveHigh => PinState::High,
            Polarity::ActiveLow => PinState::Low,
        }
    }

    fn off_state(&self) -> PinState {
        match self.polarity {
            Polarity::ActiveHigh => PinState::Low,
            Polarity::ActiveLow => PinState::High,
        }
    }

    fn set_colour_state(&mut self, colour: Colour, state: PinState) {
        match colour {
            Colour::Red => self.red.set_state(state).unwrap(),
            Colour::Green => self.green.set_state(state).unwrap(),
            Colour::Blue => self.blue.set_state(state).unwrap(),
        }
    }
}

impl<P: OutputPin> Led for LedLights<P> {
    fn on(&mut self, colour: Colour) {
        let state = self.on_state();
        self.set_colour_state(colour, state);
    }

    fn off(&mut self, colour: Colour) {
        let state = self.off_state();
        self.set_colour_state(colour, state);
    }
}
