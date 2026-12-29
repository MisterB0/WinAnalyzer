// Builds the Rust part for whatever the app is built for. Flutter runs this by itself.
import 'dart:io';

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

void main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) return;
    final code = input.config.code;
    final os = code.targetOS;
    final target = switch ((os, code.targetArchitecture)) {
      (OS.android, Architecture.arm64) => 'aarch64-linux-android',
      (OS.android, Architecture.x64) => 'x86_64-linux-android',
      (OS.iOS, Architecture.arm64)
          when code.iOS.targetSdk == IOSSdk.iPhoneSimulator =>
        'aarch64-apple-ios-sim',
      (OS.iOS, Architecture.arm64) => 'aarch64-apple-ios',
      (OS.windows, Architecture.x64) => 'x86_64-pc-windows-msvc',
      (OS.linux, Architecture.x64) => 'x86_64-unknown-linux-gnu',
      (OS.macOS, Architecture.arm64) => 'aarch64-apple-darwin',
      (final os, final cpu) => throw UnsupportedError('No build for $os $cpu'),
    };

    // Xcode starts builds without the path to Cargo.
    final home =
        Platform.environment['HOME'] ?? Platform.environment['USERPROFILE'];
    final suffix = Platform.isWindows ? '.exe' : '';
    final installed = File('$home/.cargo/bin/cargo$suffix');
    final cargo = installed.existsSync() ? installed.path : 'cargo';

    final repository = input.packageRoot.resolve('../');
    final name = target.toUpperCase().replaceAll('-', '_');
    final environment = {
      if (os == OS.android) ...{
        'CARGO_TARGET_${name}_LINKER': code.cCompiler!.compiler.toFilePath(),
        'CARGO_TARGET_${name}_RUSTFLAGS':
            '-Clink-arg=--target=$target${code.android.targetNdkApi}',
      },
      if (os == OS.iOS)
        'IPHONEOS_DEPLOYMENT_TARGET': '${code.iOS.deploymentVersion.major}.0',
    };
    final result = await Process.run(
      cargo,
      [
        ...['build', '--release', '--locked', '-p', 'winanalyzer-mobile'],
        ...['--target', target],
      ],
      workingDirectory: repository.toFilePath(),
      environment: environment,
    );
    if (result.exitCode != 0) {
      throw ProcessException(
        cargo,
        ['build', '--target', target],
        '${result.stderr}\nIs the target installed? rustup target add $target',
        result.exitCode,
      );
    }

    output.assets.code.add(
      CodeAsset(
        package: input.packageName,
        name: 'engine.dart',
        linkMode: DynamicLoadingBundled(),
        file: repository.resolve(
          'target/$target/release/${os.dylibFileName('winanalyzer_mobile')}',
        ),
      ),
    );
    output.dependencies.addAll([
      repository.resolve('Cargo.lock'),
      for (final crate in ['core', 'mobile'])
        for (final file in Directory.fromUri(
          repository.resolve('crates/$crate/'),
        ).listSync(recursive: true))
          if (file is File) file.uri,
    ]);
  });
}
