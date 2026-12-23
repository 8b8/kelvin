use super::{Agents, Event, State, wire};

impl Agents {
    pub(crate) fn busy(&mut self, event: Event) {
        match event {
            Event::Call { reply, .. } => {
                let _ = reply.send(Err(wire::PRACTICE.into()));
            }
            Event::Disconnected { session } => {
                self.denied.retain(|known| *known != session);
                self.token.iter().for_each(|token| token.forget(session));
            }
            Event::Connected { session, .. } => self.token.iter().for_each(|token| token.turn_away(session)),
            Event::Cancel { .. } => {}
        }
    }

    pub(crate) fn unknown(&self, event: &Event) -> bool {
        self.token.as_ref().zip(event.session()).is_some_and(|(token, session)| token.turned_away(session))
    }

    pub(crate) fn refuse_unknown(&mut self, event: Event) {
        match event {
            Event::Call { reply, .. } => {
                let _ = reply.send(Err(wire::UNKNOWN.into()));
            }
            Event::Disconnected { session } => self.token.iter().for_each(|token| token.forget(session)),
            Event::Connected { .. } | Event::Cancel { .. } => {}
        }
    }
}

impl State {
    pub(crate) fn hold_for_return(&mut self, event: Event) {
        match event {
            Event::Call { reply, .. } => {
                let _ = reply.send(Err(wire::PRACTICE.into()));
            }
            other => {
                if let Event::Cancel { session } | Event::Disconnected { session } = other {
                    self.cancel_agent_run(session);
                }
                self.agents.queue(other);
            }
        }
    }
}
