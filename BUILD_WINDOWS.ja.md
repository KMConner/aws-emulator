# Windows ネイティブでのビルド手順

AWS Emulator を Docker なしで Windows 上でビルドし、起動する手順です。
公式には Linux 以外でのソースからのビルドはサポートされていません。この手順は、このリポジトリに加えたローカルの変更を前提とします。

- 確認日: 2026-12-29
- 元にしたコミット: `247447d308`
- 確認した環境: Windows 11 x64、Rust 1.101.0 (`x86_64-pc-windows-msvc`)、16 論理コア、メモリ 48 GB

## 元のソースからの変更点

Lambda の Python 実行に使われる RustPython と `getrusage` (`nix` クレート) が Windows でコンパイルできないため、Lambda に依存するサービスをビルド対象から外しています。

| 対象 | 変更内容 |
|---|---|
| `core/router/Cargo.toml`、`core/router/src/lib.rs` | 459 サービスのうち、Lambda に依存しない 414 サービスだけを登録 |
| CloudFormation の `Cargo.toml` | Lambda クレートへの依存を削除 |
| CloudFormation の `src/state/provisioning/lambda_identifiers.rs` (新規) | Lambda クレートから借りていた関数と定数を移植 |
| CloudFormation の `src/state/provisioning.rs` と `provisioning/lambda_*.rs` | 上記のモジュールを使うように変更 |
| `Cargo.lock` | 依存の削除を反映 |
| `.cargo/config.toml` (新規) | Windows 用のリンク設定 (「リンクの設定」を参照) |

外した 45 サービスのソースは残っています。主なものは次のとおりです。

- Lambda、Lambda MicroVMs
- Lambda に直接依存するもの: Step Functions、ECS、SSM、Glue、Athena、SageMaker、EMR、CodeDeploy など
- 間接的に依存するもの: EventBridge、Auto Scaling、CodeBuild、Firehose、Redshift、AppConfig、AWS Backup など

これらの API を呼ぶと `UnknownService` になり、CloudFormation のテンプレートに書いても作成できません。

## 必要なもの

- Rust (`x86_64-pc-windows-msvc` ツールチェーン)
- Visual Studio の C++ ビルドツールと Windows SDK
- CMake と Ninja (Visual Studio 付属のもので可)
- 空きディスク 100 GB 以上 (`target` は約 87 GB になった)

CMake と Ninja は PATH に入れた状態で確認しました。ない場合にビルドできるかは未確認です。

## ビルド

リポジトリのルートで実行します。Visual Studio のパスは環境に合わせて変えてください。

```powershell
$cmakeRoot = "C:\Program Files\Microsoft Visual Studio\2022\Enterprise\Common7\IDE\CommonExtensions\Microsoft\CMake"
$env:PATH += ";$cmakeRoot\CMake\bin;$cmakeRoot\Ninja"
$env:AWS_LC_SYS_PREBUILT_NASM = "1"   # NASM をインストールせずに aws-lc-sys をビルドする
$env:CARGO_BUILD_JOBS = "12"          # CPU とメモリに合わせて調整する

cargo build --locked -p aws-emulator-router --bin aws-emulator
```

`target\debug\aws-emulator.exe` (約 1.9 GB) ができます。最初からビルドした場合の所要時間は約 25 分でした。

### リンクの設定

`.cargo/config.toml` に次の設定を入れています。これがないと、コンパイルは通っても最後のリンクで失敗します。

```toml
[target.x86_64-pc-windows-msvc]
linker = "rust-lld"
rustflags = ["-Clink-arg=/DEBUG:NONE"]
```

| 設定 | 避けている問題 |
|---|---|
| `linker = "rust-lld"` | 一部の `.rlib` のパスが 260 文字を超え、`link.exe` が `LNK1104` で失敗する |
| `/DEBUG:NONE` | デバッグ情報 (PDB) が 4 GB を超え、リンカーが書き出せない。`Cargo.toml` の `strip = "symbols"` では防げない |

- 環境変数 `RUSTFLAGS` を設定すると `rustflags` の指定が無視され、リンクに失敗します。
- この設定を変えると、全クレートが再コンパイルされます。古いコンパイル結果は `target` に残るので、ディスクの空きに注意してください。

## 起動

```powershell
.\target\debug\aws-emulator.exe --auth off --telemetry off
```

`https://127.0.0.1:9297` で待ち受けます。ポートは `-p` で変えられ、ポートを分ければ複数同時に起動できます。止めるには Ctrl+C を押します。データはメモリ上にだけあり、停止すると消えます。

### `--auth off` が必要な理由

既定の `--auth on` では、次のエラーで起動しません。

```text
the credentials file cannot be made owner-only on this platform
```

認証情報ファイルを本人専用の権限で作る処理が、Windows 向けに実装されていないためです。`--auth off` ではファイルを作らず、リクエストの署名も検証しません。

同じ PC のどのプログラムからも操作できるので、次の点を守ってください。

- 待ち受けアドレスは既定の `127.0.0.1` から変えない
- 本番のデータや本物のシークレットを入れない

## 接続

別の PowerShell で設定します。

```powershell
Remove-Item Env:AWS_PROFILE, Env:AWS_SESSION_TOKEN, Env:AWS_SHARED_CREDENTIALS_FILE -ErrorAction SilentlyContinue
$emulatorFiles = "$env:USERPROFILE\.aws\emulator\9297"
$env:AWS_ACCESS_KEY_ID = "dummy"
$env:AWS_SECRET_ACCESS_KEY = "dummy"
$env:AWS_ENDPOINT_URL = "https://127.0.0.1:9297"
$env:AWS_CONFIG_FILE = "$emulatorFiles\config"
$env:AWS_CA_BUNDLE = "$emulatorFiles\ca.pem"
$env:AWS_EC2_METADATA_DISABLED = "true"
$env:AWS_REGION = "ap-northeast-1"
```

接続先を確認します。`000000000000` 以外が表示されたら、本物の AWS に向いているので先に進まないでください。

```powershell
aws sts get-caller-identity --query Account --output text
```

エンドポイントには `localhost` ではなく `127.0.0.1` を使います。`localhost` では、Go SDK などが S3 のバケット名をホスト名に付けてしまいます。

## 動作確認の結果

- CloudFormation: KMS キー、エイリアス、シークレット、S3 バケットを含むスタックの作成
- KMS: `RSASSA_PSS_SHA_256` の署名と検証、暗号化と復号、エイリアスでの鍵の指定
- S3、Secrets Manager: AWS CLI と AWS SDK for Go v2 での読み書き
- DynamoDB、SQS、SNS、IAM、Kinesis、CloudWatch、CloudWatch Logs、EC2、ECR、RDS、Route 53、ACM: 基本的な呼び出しのみ

リポジトリのテストスイートは Windows では実行していません。

## 本家の更新を取り込むとき

- `core/router/Cargo.toml` と `core/router/src/lib.rs` は、本家でサービスが追加されるたびに自動生成で置き換わるため、競合しやすいファイルです。
- 新しいサービスが Lambda に依存していないかを確認します。次のコマンドの出力に `rustpython-vm`、`nix`、`python-guest-substrate` が出なければ、既知の問題は避けられています。

  ```powershell
  cargo tree -p aws-emulator-router -e normal,build --target x86_64-pc-windows-msvc --prefix none | Select-String "^(rustpython|nix |python-guest)"
  ```

- サービス間の依存を調べるときは `[dev-dependencies]` を除きます。S3 や Secrets Manager も、テストでは Lambda を参照しています。

## 参考

- [Issue #12: Windows でのコンパイルエラー](https://github.com/aws/aws-emulator/issues/12)
- [Windows 対応を試みた個人のフォーク](https://github.com/michaelbauerinc/aws-emulator/pull/1)
- [AWS Emulator User Guide](https://docs.aws.amazon.com/emulator/latest/userguide/what-is-service.html)
