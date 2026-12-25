import { Component, type ReactNode } from "react";

type Props = {
  /// Notes where the reader is, before the page changes.
  take: () => void;
  /// Puts them back there, after.
  hold: () => void;
  children: ReactNode;
};

/// Keeps a reader who has scrolled up where they are through a render that
/// takes rows away above them, as a turn's work folding does.
///
/// A class for [KeepSelection]'s reason: only one can read the page first.
export default class KeepPlace extends Component<Props> {
  getSnapshotBeforeUpdate(before: Props) {
    before.take();
    return null;
  }

  componentDidUpdate() {
    this.props.hold();
  }

  render() {
    return this.props.children;
  }
}
