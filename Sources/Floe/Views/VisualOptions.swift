import SwiftUI

/// The Now Playing cover: its shape, and whether it moves while a song plays.
/// Rows only, like the options below.
struct CoverOptions: View {
    @Environment(VisualSettings.self) private var settings
    var body: some View {
        @Bindable var settings = settings
        Picker("Cover", selection: $settings.cover) {
            Text("Disc").tag(VisualSettings.Cover.disc)
            Text("Card").tag(VisualSettings.Cover.card)
        }.pickerStyle(.segmented)
        // Only the card moves.
        Toggle("Cover motion", isOn: $settings.coverMotion).disabled(settings.cover != .card)
    }
}

/// Rows only, so the same controls sit in the cover's popover and in a Settings `Form`.
struct VisualizerOptions: View {
    @Environment(VisualSettings.self) private var settings
    var body: some View {
        @Bindable var settings = settings
        Toggle("Show visualizer", isOn: $settings.showVisualizer)
        Group {
            Picker("Style", selection: $settings.style) {
                Text("Normal").tag(VisualSettings.Style.normal)
                Text("Circular").tag(VisualSettings.Style.circular)
            }.pickerStyle(.segmented)
            // The card stands on its reflection, so nothing can ring it.
            .disabled(settings.cover == .card)
            .help(settings.cover == .card ? "The card keeps its visualizer below it." : "")
            Picker("Shape", selection: $settings.shape) {
                Text("Rays").tag(VisualSettings.Shape.rays)
                Text("Bars").tag(VisualSettings.Shape.bars)
                Text("Wave").tag(VisualSettings.Shape.wave)
            }.pickerStyle(.segmented)
            SettingsSlider("Sensitivity", value: $settings.sensitivity, range: 0.25...3,
                           displayedValue: percent(settings.sensitivity))
        }.disabled(!settings.showVisualizer)
    }
}

/// Every row of the live background, for Settings' form. The toolbar's panel
/// (`BackgroundControls`) lays the same parts out more tightly.
struct BackgroundOptions: View {
    @Environment(VisualSettings.self) private var settings
    var body: some View {
        @Bindable var settings = settings
        Toggle("Live background", isOn: $settings.liveBackground)
        Group {
            BackgroundPresetOptions()
            Picker("Kind", selection: $settings.backgroundKind) {
                ForEach(VisualSettings.BackgroundKind.allCases) { Text($0.title).tag($0) }
            }.pickerStyle(.segmented)
            BackgroundTuning()
        }.disabled(!settings.liveBackground)
        BackgroundFailure()
    }
}

private extension VisualSettings.BackgroundKind {
    var title: LocalizedStringKey {
        switch self {
        case .fluid: "Fluid"
        case .beams: "Beams"
        case .rain: "Rain"
        case .highway: "Highway"
        case .chladni: "Chladni"
        }
    }

    var symbol: String {
        switch self {
        case .fluid: "drop.fill"
        case .beams: "rays"
        case .rain: "cloud.rain.fill"
        case .highway: "road.lanes"
        case .chladni: "circle.grid.cross"
        }
    }

    /// Which kinds can light the whole frame at once: Beams' strobe, and lightning over Rain and Highway.
    var flashes: Bool { self == .beams || self == .rain || self == .highway }
}

/// The kinds as tiles, a picture and a name each: five names don't fit a
/// segmented control at the panel's width in either language.
struct BackgroundKindTiles: View {
    @Binding var selection: VisualSettings.BackgroundKind
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        HStack(spacing: 6) {
            ForEach(VisualSettings.BackgroundKind.allCases) { kind in
                let selected = kind == selection
                let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
                Button { selection = kind } label: {
                    VStack(spacing: 5) {
                        Image(systemName: kind.symbol).font(.system(size: 16, weight: .medium)).frame(height: 20)
                        Text(kind.title).font(.caption).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .frame(maxWidth: .infinity).padding(.vertical, 8).padding(.horizontal, 2)
                    .foregroundStyle(selected ? AnyShapeStyle(.white) : AnyShapeStyle(.secondary))
                    .background(selected ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.quaternary), in: shape)
                    .contentShape(shape)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .opacity(isEnabled ? 1 : 0.5)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Kind")
    }
}

/// The preset menu and the checkbox that picks one per song.
struct BackgroundPresetOptions: View {
    @Environment(VisualSettings.self) private var settings
    @ReducedMotion private var reduceMotion

    var body: some View {
        presets
        autoPreset
    }

    /// One click per preset, so looks can be compared quickly. The sliders
    /// glide to the preset's values, and touching one switches to Custom, which
    /// keeps the last hand-tuned values to come back to.
    private var presets: some View {
        Picker("Preset", selection: Binding(get: { settings.backgroundPreset }, set: { preset in
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.2)) { settings.choose(preset) }
        })) {
            Section("General") {
                ForEach(BackgroundPreset.general) { Text(LocalizedStringKey($0.title)).tag($0) }
            }
            Section("Genres") {
                ForEach(BackgroundPreset.genres) { Text(LocalizedStringKey($0.title)).tag($0) }
            }
            Divider()
            Text("Custom").tag(BackgroundPreset.custom)
        }
        .pickerStyle(.menu)
    }

    /// Picks the preset per song. Choosing a preset or moving a slider by hand
    /// unticks it (rather than pausing it for one song), so the checkbox always
    /// says whether the look will change on the next song.
    @ViewBuilder private var autoPreset: some View {
        @Bindable var settings = settings
        // The caption sits in the toggle's label: under the checkbox's title in
        // the popover, as the row's subtitle in Settings.
        Toggle(isOn: $settings.autoPreset) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Auto preset")
                if settings.autoPreset, let status = settings.autoStatus {
                    caption(status)
                        .font(.callout).foregroundStyle(.secondary)
                        .lineLimit(2).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .help("Picks a preset for each song from its genre on Spotify, or from how it sounds. Choosing a preset or moving a slider turns it off.")
    }

    private func caption(_ status: AutoPresetStatus) -> Text {
        switch status {
        case .choosing: Text("Choosing a preset for this song…")
        case let .genre(preset, genre): Text("\(Text(LocalizedStringKey(preset.title))) · from genre: \(genre)")
        case let .sound(preset): Text("\(Text(LocalizedStringKey(preset.title))) · from the sound")
        case let .noGenre(preset): Text("\(Text(LocalizedStringKey(preset.title))) · no genre found")
        }
    }
}

/// What a preset sets, to adjust by hand. Rows that don't apply to the selected
/// kind stay in place, disabled, so switching kinds doesn't make the panel jump.
struct BackgroundTuning: View {
    @Environment(VisualSettings.self) private var settings
    var body: some View {
        @Bindable var settings = settings
        SettingsSlider("Reactivity", value: $settings.reactivity, range: 0...2,
                       displayedValue: percent(settings.reactivity))
        SettingsSlider("Speed", value: $settings.motionSpeed, range: VisualSettings.speedRange,
                       displayedValue: percent(settings.motionSpeed))
        SettingsSlider("Glow", value: $settings.glow, range: VisualSettings.glowRange,
                       displayedValue: percent(settings.glow))
        SettingsSlider("Vividness", value: $settings.vividness, range: VisualSettings.vividnessRange,
                       displayedValue: percent(settings.vividness))
        SettingsSlider("Blur", value: $settings.liveBlur, range: VisualSettings.liveBlurRange,
                       displayedValue: percent(settings.liveBlur))
        SettingsSlider("Bass punch", value: $settings.punch, range: VisualSettings.punchRange,
                       displayedValue: percent(settings.punch))
            .disabled(settings.backgroundKind == .chladni && settings.chladniMode == .physical)
        SettingsSlider("Figure size", value: $settings.figureSize, range: VisualSettings.figureSizeRange,
                       displayedValue: percent(settings.figureSize))
            .disabled(settings.backgroundKind != .chladni)
        if settings.backgroundKind == .chladni {
            Picker("Plate mode", selection: $settings.chladniMode) {
                Text("Musical").tag(VisualSettings.ChladniMode.musical)
                Text("Physical").tag(VisualSettings.ChladniMode.physical)
            }
            .pickerStyle(.segmented)
            .help("Musical follows the melody and beat. Physical lets the sand settle where an aluminum plate vibrates least.")
            Toggle("Off-center drive", isOn: $settings.offCenterDrive)
                .disabled(settings.chladniMode != .physical)
                .help("Shake the plate away from its center to reveal asymmetric patterns.")
        } else {
            SettingsStepper("Beam count", value: $settings.beamCount, range: VisualSettings.beamCountRange)
                .disabled(settings.backgroundKind != .beams)
            Toggle(isOn: $settings.strobe) { Text(flashLabel) }
                .disabled(!settings.backgroundKind.flashes)
        }
    }

    private var flashLabel: LocalizedStringKey {
        settings.backgroundKind == .rain || settings.backgroundKind == .highway ? "Lightning" : "Strobe on the beat"
    }
}

/// Why there is no live background, when the Mac can't draw one.
struct BackgroundFailure: View {
    @Environment(VisualizationModel.self) private var visualization
    @Environment(VisualSettings.self) private var settings
    var body: some View {
        if settings.liveBackground, let error = visualization.backgroundFailure {
            Text(error).font(.callout).foregroundStyle(.orange)
        }
    }
}

/// A slider's value as a whole percentage, rounded (1.149 reads 115%, not 114%).
private func percent(_ value: Double) -> Text { Text("\(Int((value * 100).rounded()))%") }

/// The toolbar's panel: the live background and nothing else. What a person
/// changes from song to song is on top (on or off, which kind, which preset);
/// the nine rows of finer adjustment wait under Fine-tune, which stays as it was
/// left. With the cover and the visualizer it was nineteen rows, taller than a
/// small window; those two now open from the cover they change (`CoverControls`).
struct BackgroundControls: View {
    @Environment(VisualSettings.self) private var settings
    @AppStorage("backgroundFineTune") private var fineTune = false

    var body: some View {
        @Bindable var settings = settings
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Live background").font(.title3.bold())
                Spacer()
                Toggle("Live background", isOn: $settings.liveBackground)
                    .labelsHidden().toggleStyle(.switch).controlSize(.small)
            }
            Group {
                BackgroundKindTiles(selection: $settings.backgroundKind)
                VStack(alignment: .leading, spacing: 9) { BackgroundPresetOptions() }
                DisclosureGroup("Fine-tune", isExpanded: $fineTune) {
                    VStack(alignment: .leading, spacing: 9) {
                        BackgroundTuning()
                        Text("Motion stops when playback pauses or Tint is in the background. Reduce Motion keeps the effects still. Live backgrounds use extra energy.")
                            .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                            .padding(.top, 3)
                    }
                    .padding(.top, 9)
                }
            }.disabled(!settings.liveBackground)
            BackgroundFailure()
        }
        .environment(\.settingsLabelWidth, 92) // one label column, so the sliders line up
        .padding(20).frame(width: 340)
    }
}

/// What a click on Now Playing's cover opens: the cover's shape, and the
/// visualizer round it or under it. Both are seen only there, so they are set
/// there, beside what they change.
struct CoverControls: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Cover and visualizer").font(.title3.bold())
            CoverOptions()
            Divider()
            VisualizerOptions()
        }
        .environment(\.settingsLabelWidth, 92)
        .padding(20).frame(width: 320)
    }
}
