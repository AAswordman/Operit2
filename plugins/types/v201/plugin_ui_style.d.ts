/**
 * Plugin-owned UI style API.
 *
 * These methods edit only the plugin UI style contract; they never alter the
 * host application's own rounded geometry. Plugin panels, WebViews and Compose
 * DSL surfaces can read `theme.style` from the runtime theme snapshot or call
 * these methods to adopt inked manga styling.
 */
import './software_settings';

declare module './software_settings' {
    namespace SoftwareSettings {
        interface PluginUiStyleOptions {
            /** Corner radius in logical pixels (0 = square corners). 0..32, default 8. */
            pluginUiCornerRadius?: number;
            /** Ink outline width in logical pixels. 0..8, default 0. */
            pluginUiOutlineWidth?: number;
            /** Ink outline color as #RRGGBBAA, or null to inherit the theme outline. */
            pluginUiOutlineColor?: string | null;
            /** Use offset hard shadows instead of blurred shadows. */
            pluginUiHardShadow?: boolean;
            /** Hard shadow offset in logical pixels. 0..16, default 4. */
            pluginUiHardShadowOffset?: number;
            /** Display font family or persisted font resource path. */
            pluginUiDisplayFont?: string | null;
            /** Body font family or persisted font resource path. */
            pluginUiBodyFont?: string | null;
            /** Monospace font family or persisted font resource path. */
            pluginUiMonoFont?: string | null;
            /** Halftone screentone overlay for plugin panels. */
            pluginUiScreentone?: boolean;
            /** Halftone opacity. 0..1, default 0.16. */
            pluginUiScreentoneOpacity?: number;
            /** Diagonal speed-line overlay for plugin panels. */
            pluginUiSpeedLines?: boolean;
            /** auto | rounded | inked. */
            pluginUiSurfaceStyle?: 'auto' | 'rounded' | 'inked';
            /** Preferred button height in logical pixels. 28..96, default 44. */
            pluginUiButtonHeight?: number;
            /** Spacing multiplier. 0.5..2, default 1. */
            pluginUiSpacingScale?: number;
        }

        interface PluginUiStyleSnapshot extends Required<PluginUiStyleOptions> {}

        /** Reads the plugin-owned UI style with neutral defaults applied. */
        function getPluginUiStyle(): Promise<PluginUiStyleSnapshot>;

        /** Patches selected plugin-owned UI style fields and returns the resulting style. */
        function setPluginUiStyle(style: PluginUiStyleOptions): Promise<PluginUiStyleSnapshot>;

        /** Resets all or selected plugin-owned UI style fields to neutral defaults. */
        function resetPluginUiStyle(
            keys?: Array<keyof PluginUiStyleOptions>
        ): Promise<PluginUiStyleSnapshot>;
    }
}
